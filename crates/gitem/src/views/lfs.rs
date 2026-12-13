//! Inspect LFS metadata without smudging a blob or contacting a remote.
use egui::{RichText, Ui};
use gitem_core::lfs::{Object, Pointer};
use gitem_core::ops;

use super::Tab;
use crate::action::Cx;
use crate::forms;
use crate::task::Task;
use crate::widgets::*;

pub(super) fn size(bytes: u64) -> String {
    for (scale, unit) in [(1 << 40, "TiB"), (1 << 30, "GiB"), (1 << 20, "MiB"), (1024, "KiB")] {
        if bytes >= scale {
            return format!("{:.1} {unit}", bytes as f64 / scale as f64);
        }
    }
    format!("{bytes} B")
}

pub(super) fn object(ui: &mut Ui, cx: &mut Cx, name: &str, pointer: &Pointer) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(name);
        chip(ui, &size(pointer.size), cx.pal.accent);
        let short = gitem_core::util::prefix(&pointer.oid, 12);
        if ui
            .button(RichText::new(format!("SHA-256  {short}")).monospace())
            .on_hover_text(format!("Copy object ID\n{}\n{} bytes", pointer.oid, pointer.size))
            .clicked()
        {
            cx.copy(pointer.oid.clone());
        }
    });
}

pub(super) fn pointer_panel(ui: &mut Ui, cx: &mut Cx, pointer: &Pointer, working_path: Option<&str>) {
    ui.add_space(8.0);
    object(ui, cx, "Git LFS pointer", pointer);
    ui.label(if working_path.is_some() {
        "This file is a placeholder. Check out cached content or pull the object from the remote to use it."
    } else {
        "This revision stores a reference to a large file. The file contents are stored separately in Git LFS."
    });
    ui.horizontal_wrapped(|ui| {
        if let Some(path) = working_path {
            restore_buttons(ui, cx, path);
        }
        if ui.button("Open Git LFS").clicked() {
            cx.open(Tab::lfs());
        }
    });
}

/// These actions only target the working copy. Never offer them for a historical blob.
fn restore_buttons(ui: &mut Ui, cx: &mut Cx, path: &str) {
    for (label, download, help) in [
        ("Check out this file", false, "Use the local LFS cache without downloading anything"),
        ("Pull this file", true, "Download and check out just this file for the current revision"),
    ] {
        if let Some(op) = ops::lfs_restore(path, download)
            && op_button(ui, &cx.data.ops_now, label, &op).on_hover_text(help).clicked()
        {
            cx.run(op);
        }
    }
}

#[derive(Default)]
pub(super) struct Inventory {
    list: Task<Vec<Object>>,
    generation: Option<(u64, u64)>,
    query: String,
    pointers: bool,
    missing: bool,
    visible: Vec<usize>,
    counts: Option<(usize, usize, bool)>,
}

impl Inventory {
    pub(super) fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let generation = (cx.data.status_gen, cx.data.refs_gen);
        if self.list.poll() {
            self.counts = None;
        }
        if self.generation != Some(generation) && !self.list.busy() && !cx.data.ops_busy {
            self.generation = Some(generation);
            self.list.spawn_git(ui.ctx(), cx.repo, |r| r.lfs_objects());
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading("Git LFS");
            if small_button(ui, "Refresh").clicked() {
                self.generation = None;
                ui.ctx().request_repaint();
            }
            if self.list.busy() {
                ui.add(spinner(15.0));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, help, op) in [
                ("Fetch objects", "Download objects to the local cache without changing files", ops::lfs_fetch()),
                (
                    "Check out cached",
                    "Restore missing files and placeholders from the local cache, keeping modified files",
                    ops::lfs_checkout(),
                ),
                ("Pull objects", "Download and check out the current revision's LFS content", ops::lfs_pull()),
            ] {
                if op_button(ui, &cx.data.ops_now, label, &op).on_hover_text(help).clicked() {
                    cx.run(op);
                }
            }
            let op = ops::lfs_prune();
            if op_button(ui, &cx.data.ops_now, "Prune old objects", &op).clicked() {
                cx.confirm(
                    "Prune old LFS objects?",
                    "Remove older objects from the local cache. You may need to download them again when switching revisions.",
                    "Prune",
                    op,
                );
            }
        });
        ui.label(RichText::new("Fetch downloads to the cache. Checkout uses cached content offline. Pull does both. These actions apply to the current checkout, regardless of the list filter.").small().color(p.dim));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Install in this repository").clicked() {
                cx.run(ops::lfs_install());
            }
            if ui.button("Track a pattern…").clicked() {
                cx.form(forms::lfs_track_form());
            }
            if ui.button("Stop tracking…").clicked() {
                cx.form(forms::lfs_pattern_form("Stop tracking a pattern", "Stop tracking", ops::lfs_untrack));
            }
            if ui.button("Lock a file…").on_hover_text("Needs a server that supports locks").clicked() {
                cx.form(forms::lfs_pattern_form("Lock a file", "Lock", ops::lfs_lock));
            }
            if ui.button("Unlock a file…").clicked() {
                cx.form(forms::lfs_unlock_form());
            }
        });
        ui.separator();
        if let Some(e) = &self.list.error {
            ui.colored_label(p.warn, "Could not list LFS files. If Git LFS is missing, install git-lfs first. Repository setup only configures an existing installation.");
            ui.add(egui::Label::new(e.as_str()).selectable(true));
            return;
        }
        let Some(files) = self.list.get() else { return };
        if files.is_empty() {
            ui.label("No indexed LFS files. Track a pattern and stage a matching file to see it here.");
            return;
        }
        let fresh = self.counts.is_none();
        let (pointers, missing, known) = *self.counts.get_or_insert_with(|| {
            let mut pointers = 0;
            let mut missing = 0;
            let mut known = true;
            for file in files {
                pointers += usize::from(!file.checkout);
                missing += usize::from(file.downloaded == Some(false));
                known &= file.downloaded.is_some();
            }
            (pointers, missing, known)
        });
        if !known {
            self.missing = false;
        }
        let mut changed = fresh;
        ui.horizontal_wrapped(|ui| {
            ui.strong(plural(files.len(), "tracked file", "tracked files"));
            changed |= ui.toggle_value(&mut self.pointers, format!("{pointers} not checked out")).changed();
            if known {
                changed |= ui.toggle_value(&mut self.missing, format!("{missing} missing from cache")).changed();
            } else {
                ui.weak("Cache status unavailable with this version of Git LFS");
            }
            changed |= ui.add(input(&mut self.query).hint_text("Filter path or object ID").desired_width(200.0)).changed();
        });
        if changed {
            let q = self.query.trim().to_lowercase();
            self.visible.clear();
            self.visible.extend(files.iter().enumerate().filter_map(|(i, file)| {
                ((!self.pointers || !file.checkout)
                    && (!self.missing || file.downloaded == Some(false))
                    && (q.is_empty() || file.oid.contains(&q) || file.path.to_lowercase().contains(&q)))
                .then_some(i)
            }));
        }
        if self.visible.is_empty() {
            ui.weak("No matching LFS files");
        }
        let height = 30.0;
        visible_rows(ui, height + ui.spacing().item_spacing.y, self.visible.len(), |ui, range| {
            for i in range {
                let file = &files[self.visible[i]];
                let (rect, response) = keyed_row(ui, height, false, &p, ("lfs", &file.path));
                let mut cell = rect.shrink2(egui::vec2(6.0, 0.0));
                let (label, color) = if file.checkout { ("Checked out", p.good) } else { ("Not checked out", p.warn) };
                paint_text(ui, cell, label, prop(12.0), color);
                cell.min.x += 108.0;
                if cell.width() > 160.0 {
                    let (label, color) = match file.downloaded {
                        Some(true) => ("Cached", p.dim),
                        Some(false) => ("Missing", p.warn),
                        None => ("Unknown", p.faint),
                    };
                    paint_text(ui, cell, label, prop(12.0), color);
                    cell.min.x += 75.0;
                }
                if cell.width() > 220.0 {
                    if let Some(bytes) = file.size {
                        paint_text(ui, cell, &size(bytes), mono(12.0), p.dim);
                    }
                    cell.min.x += 95.0;
                }
                if cell.width() > 300.0 {
                    paint_text(ui, cell, gitem_core::util::prefix(&file.oid, 10), mono(12.0), p.faint);
                    cell.min.x += 90.0;
                }
                if cell.is_positive() {
                    paint_path(ui, cell, &file.path, &p);
                }
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{}  {label}", file.path)));
                if response.clicked() {
                    cx.open(Tab::file(&file.path, None, None));
                }
                response.context_menu(|ui| {
                    if !file.checkout {
                        restore_buttons(ui, cx, &file.path);
                    }
                    if ui.button("Copy path").clicked() {
                        cx.copy(file.path.clone());
                        ui.close();
                    }
                    if ui.button("Copy object ID").clicked() {
                        cx.copy(file.oid.clone());
                        ui.close();
                    }
                    if ui.button("File history").clicked() {
                        cx.open(Tab::file_history(&file.path));
                        ui.close();
                    }
                });
                response.on_hover_ui(|ui| {
                    ui.label(&file.path);
                    ui.monospace(&file.oid);
                });
            }
        });
    }
}
