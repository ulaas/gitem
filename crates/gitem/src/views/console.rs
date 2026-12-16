//! Git console: a transcript of every git command gitem runs, with the ability
//! to run your own. Output of your commands appears inline.
use egui::{RichText, Ui};
use gitem_core::ops;
use gitem_core::runner::LogEntry;

use crate::chrome::icon;

use crate::action::Cx;
use crate::widgets::*;

/// How many entries are drawn at first, and how many more each time someone asks. Each one
/// can be a page of git's output, and they have different heights.
const SHOWN_STEP: usize = 200;

pub struct ConsoleView {
    input: String,
    show_reads: bool,
    failures: bool,
    local: bool,
    filter: String,
    stick: bool,
    shown: usize,
    /// Cards whose long output is unfolded.
    open: std::collections::HashSet<u64>,
}

impl Default for ConsoleView {
    fn default() -> Self {
        Self { input: String::new(), show_reads: false, failures: false, local: false, filter: String::new(), stick: true, shown: SHOWN_STEP, open: Default::default() }
    }
}

impl ConsoleView {
    pub fn key(&self) -> String {
        "console".into()
    }
    pub fn title(&self) -> String {
        "Console".into()
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icon::MAGNIFYING_GLASS).color(p.dim));
            let mut changed = ui.add(input(&mut self.filter).hint_text("Filter commands").desired_width(190.0)).changed();
            ui.add_space(6.0);
            changed |= ui.checkbox(&mut self.show_reads, "Show background reads").changed();
            changed |= ui.checkbox(&mut self.failures, "Failures only").on_hover_text("Commands that returned a nonzero exit code").changed();
            changed |= ui.checkbox(&mut self.local, "This repository").changed();
            ui.checkbox(&mut self.stick, "Follow");
            if changed { self.shown = SHOWN_STEP; }
            if crate::widgets::small_button(ui, "Clear").clicked()
                && let Ok(mut l) = cx.repo.git.log.lock() {
                    l.clear();
                }
        });
        ui.separator();
        egui::Panel::bottom("console-input").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::TERMINAL_WINDOW).color(p.dim));
                ui.label(RichText::new("git").monospace().strong().color(p.accent));
                let r = ui.add(crate::widgets::input(&mut self.input).font(egui::TextStyle::Monospace).hint_text("log --oneline -5").desired_width(ui.available_width() - 60.0));
                let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Run").clicked() || go) && !self.input.trim().is_empty() {
                    let line = self.input.trim().strip_prefix("git ").unwrap_or(self.input.trim()).to_string();
                    let args = ops::split_command_line(&line);
                    cx.run(ops::raw(args));
                    self.input.clear();
                    r.request_focus();
                }
            });
            ui.add_space(4.0);
        });
        let q = self.filter.to_lowercase();
        let root = cx.repo.root.display().to_string();
        // Up to 2,000 entries of 8 KB each, so no copy of them all per frame. Workers wait for
        // this lock no longer than a frame, and only to add a line.
        let log = cx.repo.git.log.clone();
        let Ok(entries) = log.lock() else { return };
        let matching: Vec<_> = entries.iter().filter(|e| {
            (self.show_reads || e.is_write)
                && (!self.failures || e.code != 0)
                && (!self.local || e.cwd == root)
                && (q.is_empty() || e.command.to_lowercase().contains(&q))
        }).collect();
        if matching.is_empty() {
            let empty = entries.is_empty();
            drop(matching);
            drop(entries);
            let (title, hint) = if empty {
                ("No commands yet", "Commands will appear here as they run.")
            } else if !q.is_empty() || self.failures || self.local {
                ("Nothing to show", "Try clearing a filter to see more commands.")
            } else {
                ("Nothing to show", "Enable Show background reads to see the commands Gitem runs automatically.")
            };
            if ui.available_height() < 150.0 {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(title);
                    ui.label(RichText::new(hint).small().color(p.dim));
                });
            } else {
                empty_state(ui, title, hint, &p);
            }
            return;
        }
        let older = matching.len().saturating_sub(self.shown);
        egui::ScrollArea::vertical().id_salt("console").stick_to_bottom(self.stick).auto_shrink([false, false]).min_scrolled_height(0.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if older > 0 && crate::widgets::small_button(ui, format!("Show {} older", older.min(SHOWN_STEP))).clicked() {
                self.shown += SHOWN_STEP;
            }
            for e in &matching[older..] {
                self.entry(ui, e, &root, cx);
            }
            ui.add_space(2.0);
        });
    }

    /// One command as a card: what was run and how it went on top, git's output under it.
    fn entry(&mut self, ui: &mut Ui, e: &LogEntry, root: &str, cx: &mut Cx) {
        let p = cx.pal.clone();
        let ok = e.code == 0;
        let mark = if !ok { p.danger } else if e.is_write { p.good } else { p.faint };
        let card = egui::Frame::new().fill(p.panel2).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(egui::Margin { left: 12, right: 10, top: 6, bottom: 7 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.label(RichText::new(duration(e.millis)).small().color(p.faint)).on_hover_text(format!("{} ms", e.millis));
                    if !ok { chip(ui, &format!("Exit {}", e.code), p.danger); }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new(if ok { icon::CHECK_CIRCLE } else { icon::X_CIRCLE }).color(mark));
                        ui.add(egui::Label::new(command_job(&e.command, e.is_write, &p)).wrap().selectable(true)).context_menu(|ui| {
                            if ui.button("Copy command").clicked() { cx.copy(e.command.clone()); ui.close(); }
                            if !e.output.is_empty() && ui.button("Copy output").clicked() { cx.copy(e.output.clone()); ui.close(); }
                        });
                    });
                });
            });
            if !e.cwd.is_empty() && e.cwd != root {
                ui.label(RichText::new(format!("{} {}", icon::FOLDER_SIMPLE, e.cwd)).small().color(p.faint));
            }
            let out = e.output.trim_end_matches(['\n', '\r', ' ']);
            if !out.trim().is_empty() {
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (&e.command, &e.cwd, e.millis, e.output.len()).hash(&mut h);
                    h.finish()
                };
                let lines = out.lines().count();
                let open = self.open.contains(&key);
                let shown = if lines > FOLDED_LINES && !open { out.lines().take(FOLDED_LINES).collect::<Vec<_>>().join("\n") } else { out.to_string() };
                egui::Frame::new().fill(p.bg).corner_radius(4.0).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(shown).font(egui::FontId::monospace(11.5)).color(if ok { p.dim } else { p.text })).wrap().selectable(true));
                    if lines > FOLDED_LINES {
                        let label = if open { "Show less".to_string() } else { format!("Show all {lines} lines") };
                        if ui.add(egui::Label::new(RichText::new(label).small().color(p.accent)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            if open { self.open.remove(&key); } else { self.open.insert(key); }
                        }
                    }
                });
            }
        });
        // A strip down the card's left edge says at a glance how it went.
        let r = card.response.rect;
        let strip = egui::Rect::from_min_max(r.min + egui::vec2(1.0, 1.0), egui::pos2(r.min.x + 4.0, r.max.y - 1.0));
        ui.painter().rect_filled(strip, egui::CornerRadius { nw: 5, sw: 5, ne: 0, se: 0 }, mark);
    }
}

/// How many lines of output a card shows before it's folded.
const FOLDED_LINES: usize = 12;

fn duration(ms: u128) -> String {
    if ms < 1000 { format!("{ms} ms") } else if ms < 60_000 { format!("{:.1} s", ms as f64 / 1000.0) } else { format!("{}m {}s", ms / 60_000, ms % 60_000 / 1000) }
}

/// "git" in the accent colour and the rest as plain text, as a shell prompt would.
fn command_job(command: &str, is_write: bool, p: &crate::theme::Palette) -> egui::text::LayoutJob {
    let font = egui::FontId::monospace(12.5);
    let mut job = egui::text::LayoutJob::default();
    let rest = command.strip_prefix("git ").map(|r| {
        job.append("git ", 0.0, egui::TextFormat::simple(font.clone(), p.accent));
        r
    }).unwrap_or(command);
    job.append(rest, 0.0, egui::TextFormat::simple(font, if is_write { p.text } else { p.dim }));
    job
}
