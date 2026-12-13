//! Git console: a transcript of every git command gitem runs, with the ability
//! to run your own. Output of your commands appears inline.
use egui::{RichText, Ui};
use gitem_core::ops;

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
}

impl Default for ConsoleView {
    fn default() -> Self {
        Self { input: String::new(), show_reads: false, failures: false, local: false, filter: String::new(), stick: true, shown: SHOWN_STEP }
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
            let mut changed = ui.checkbox(&mut self.show_reads, "Show background reads").changed();
            changed |= ui.checkbox(&mut self.failures, "Failures only").on_hover_text("Commands that returned a nonzero exit code").changed();
            changed |= ui.checkbox(&mut self.local, "This repository").changed();
            ui.checkbox(&mut self.stick, "Follow");
            changed |= ui.add(input(&mut self.filter).hint_text("Filter commands").desired_width(190.0)).changed();
            if changed { self.shown = SHOWN_STEP; }
            if crate::widgets::small_button(ui, "Clear").clicked()
                && let Ok(mut l) = cx.repo.git.log.lock() {
                    l.clear();
                }
        });
        ui.separator();
        egui::Panel::bottom("console-input").show(ui, |ui| {
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("git").monospace().color(p.accent));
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
            ui.add_space(2.0);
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
            if older > 0 && crate::widgets::small_button(ui, format!("Show {} older", older.min(SHOWN_STEP))).clicked() {
                self.shown += SHOWN_STEP;
            }
            for e in &matching[older..] {
                if !e.cwd.is_empty() && e.cwd != root {
                    ui.label(RichText::new(&e.cwd).small().color(p.faint));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(if e.code == 0 { "\u{E182}" } else { "\u{E4F6}" }).color(if e.code == 0 { p.good } else { p.danger }));
                    if e.code != 0 { chip(ui, &format!("Exit {}", e.code), p.danger); }
                    ui.add(egui::Label::new(RichText::new(&e.command).monospace().color(if e.is_write { p.text } else { p.dim })).wrap().selectable(true)).context_menu(|ui| {
                        if ui.button("Copy command").clicked() { cx.copy(e.command.clone()); ui.close(); }
                        if !e.output.is_empty() && ui.button("Copy output").clicked() { cx.copy(e.output.clone()); ui.close(); }
                    });
                    ui.label(RichText::new(format!("{} ms", e.millis)).small().color(p.faint));
                });
                if !e.output.trim().is_empty() {
                    ui.add(egui::Label::new(RichText::new(e.output.trim_end()).monospace().small().color(p.dim)).selectable(true));
                }
            }
        });
    }
}
