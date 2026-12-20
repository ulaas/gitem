//! The visual merge tool: synchronised Ours / Result / Theirs panes (optionally
//! Base), per-conflict resolutions, inline editing, and auto-merged regions.
use std::path::PathBuf;

use egui::{Color32, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use gitem_core::RepoOp;
use gitem_core::merge::{self, MergeDoc, Region, Resolution, has_conflict_markers, plain, plain_text};
use gitem_core::{ops, util};

use crate::action::Cx;
use crate::task::Task;
use crate::views::Tab;
use crate::theme::Palette;
use crate::widgets::*;

const COLLAPSE_CONTEXT: usize = 3;

pub enum MergeSource {
    /// A conflicted path in the current repository (index stages 1, 2, 3).
    Repo(String),
    /// Standalone mergetool mode with explicit files.
    Files { base: PathBuf, local: PathBuf, remote: PathBuf, merged: PathBuf },
}

struct Loaded {
    lfs: [Option<gitem_core::lfs::Pointer>; 3],
    doc: MergeDoc,
    binary: bool,
    missing_ours: bool,
    missing_theirs: bool,
    /// Which versions of the file this was loaded from.
    signature: String,
    /// The merge of the three versions alone, when the file on disk differs from it.
    fresh: Option<MergeDoc>,
    /// The file's bytes as read, if it could be shown. Saving compares against these.
    disk: Option<Vec<u8>>,
    /// The file on disk, for plain editing: its conflict markers aren't well formed.
    raw: Option<String>,
    /// The file exists but isn't text this tool can show without altering it.
    disk_unreadable: bool,
}

/// Bytes as text, only if nothing would be altered by treating them so. Lossy
/// decoding would write replacement characters into the file on save.
fn exact_text(b: &[u8]) -> Option<&str> {
    if util::is_binary(b) { None } else { std::str::from_utf8(b).ok() }
}

/// Whether the index holds this stage of a conflict. An empty file is still a version:
/// only its absence means that side deleted the file.
fn has_stage(signature: &str, stage: u8) -> bool {
    signature.lines().any(|l| l.split('\t').next().is_some_and(|meta| meta.ends_with(&format!(" {stage}"))))
}

/// The versions to merge, and the file on disk if there is one. The file decides what's
/// shown: it may hold hand edits or an earlier partial save, and those must survive.
fn build_doc(git: &gitem_core::GitExe, b: Vec<u8>, o: Vec<u8>, t: Vec<u8>, signature: String, disk: Option<Vec<u8>>, empty_is_nothing: bool) -> Loaded {
    let in_repo = !signature.is_empty();
    let (missing_ours, missing_theirs) = (in_repo && !has_stage(&signature, 2), in_repo && !has_stage(&signature, 3));
    let lfs = [&b, &o, &t].map(|v| gitem_core::lfs::pointer(v));
    let mut loaded = Loaded { lfs, doc: MergeDoc::default(), binary: true, missing_ours, missing_theirs, signature, fresh: None, disk: None, raw: None, disk_unreadable: false };
    if loaded.lfs.iter().any(Option::is_some) { return loaded; }
    let (Some(bt), Some(ot), Some(tt)) = (exact_text(&b), exact_text(&o), exact_text(&t)) else { return loaded };
    loaded.binary = false;
    let disk_text = disk.as_deref().filter(|d| !(empty_is_nothing && d.is_empty())).and_then(exact_text);
    loaded.disk_unreadable = disk.as_ref().is_some_and(|d| !d.is_empty()) && disk_text.is_none();
    // With core.autocrlf the versions are LF while the file is CRLF, and it should stay so.
    loaded.doc = match disk_text {
        Some(d) if merge::worktree_uses_crlf(d, [bt, ot, tt]) => MergeDoc::checked_with_git(git, &merge::to_crlf(bt), &merge::to_crlf(ot), &merge::to_crlf(tt)),
        _ => MergeDoc::checked_with_git(git, bt, ot, tt),
    };
    let Some(text) = disk_text else {
        if !loaded.disk_unreadable {
            loaded.disk = disk;
        }
        return loaded;
    };
    if loaded.doc.matches_marked_text(text) {
        // The file is as git wrote it, so the finer view of the three versions is the same text.
    } else if let Some(on_disk) = MergeDoc::from_marked_text(text, &loaded.doc) {
        loaded.fresh = Some(std::mem::replace(&mut loaded.doc, on_disk));
    } else {
        loaded.raw = Some(text.to_string());
        loaded.fresh = Some(loaded.doc.clone());
    }
    loaded.disk = disk;
    loaded
}

pub struct MergeView {
    pub source: MergeSource,
    doc: Task<Loaded>,
    started: bool,
    show_base: bool,
    /// The conflict last jumped to. None until the first jump.
    current: Option<usize>,
    /// How far the panes' text is scrolled sideways.
    text_x: f32,
    /// The widest line in characters, and what it was worked out for.
    widest: ((usize, usize, bool), usize),
    scroll_to: Option<usize>,
    editing: Option<(usize, String)>,
    raw_mode: bool,
    raw_text: String,
    expanded: Vec<usize>,
    saved: bool,
    pub finished: Option<bool>,
    check: Task<String>,
    checked_gen: u64,
    /// The file is no longer in conflict, so saving here would overwrite newer work.
    resolved: bool,
    /// What the two sides are called. A rebase replays your commits onto the
    /// upstream, so there "ours" is the upstream and "theirs" is your own work.
    sides: (&'static str, &'static str),
    ai: Task<Vec<(usize, Vec<String>)>>,
    /// Testing aid: resolve everything to theirs and save without a click.
    pub auto_accept: bool,
    /// The newest load has been taken into the fields below.
    load_seen: bool,
    /// The file's bytes when last read or written here.
    disk_seen: Option<Vec<u8>>,
    /// What the file would hold with nothing further decided, for spotting unsaved work.
    clean_text: String,
    /// Asked whether to replace what's on disk with a fresh merge.
    confirm_restart: bool,
    /// The file changed since it was read: a save (and whether to mark it) awaiting a yes.
    pending_save: Option<bool>,
}

impl MergeView {
    pub fn for_repo_path(path: &str) -> Self {
        Self::with_source(MergeSource::Repo(path.to_string()))
    }

    pub fn with_source(source: MergeSource) -> Self {
        Self {
            source,
            doc: Task::default(),
            started: false,
            show_base: false,
            current: None,
            text_x: 0.0,
            widest: ((usize::MAX, 0, false), 0),
            scroll_to: None,
            editing: None,
            raw_mode: false,
            raw_text: String::new(),
            expanded: Vec::new(),
            saved: false,
            finished: None,
            check: Task::default(),
            checked_gen: 0,
            resolved: false,
            sides: ("ours", "theirs"),
            ai: Task::default(),
            auto_accept: false,
            load_seen: false,
            disk_seen: None,
            clean_text: String::new(),
            confirm_restart: false,
            pending_save: None,
        }
    }

    /// What closing this tab would lose. Saved work and a resolved file are safe.
    pub fn unsaved(&self) -> Option<String> {
        if self.resolved {
            return None;
        }
        let loaded = self.doc.get().filter(|l| !l.binary)?;
        let now = if self.raw_mode { self.raw_text.clone() } else { loaded.doc.render("ours", "theirs") };
        (self.load_seen && (self.editing.is_some() || now != self.clean_text)).then(|| format!("{}: conflict resolutions not saved", self.title()))
    }

    pub fn key(&self) -> String {
        match &self.source {
            MergeSource::Repo(p) => format!("merge:{p}"),
            MergeSource::Files { merged, .. } => format!("merge:{}", merged.display()),
        }
    }

    pub fn title(&self) -> String {
        let p = match &self.source {
            MergeSource::Repo(p) => p.clone(),
            MergeSource::Files { merged, .. } => merged.display().to_string(),
        };
        format!("Merge {}", p.rsplit(['/', '\\']).next().unwrap_or(&p))
    }

    fn start(&mut self, ui: &Ui, cx: &Cx) {
        self.started = true;
        self.load_seen = false;
        let repo = cx.repo.clone();
        match &self.source {
            MergeSource::Repo(p) => {
                let p = p.clone();
                self.doc.spawn(ui.ctx(), move || -> Result<Loaded, String> {
                    let disk = std::fs::read(repo.root.join(&p)).ok();
                    Ok(build_doc(&repo.git, repo.stage_content(1, &p), repo.stage_content(2, &p), repo.stage_content(3, &p), repo.unmerged_signature(&p), disk, false))
                });
            }
            MergeSource::Files { base, local, remote, merged } => {
                let (b, l, r, m) = (base.clone(), local.clone(), remote.clone(), merged.clone());
                self.doc.spawn(ui.ctx(), move || -> Result<Loaded, String> {
                    let rd = |p: &PathBuf| std::fs::read(p).unwrap_or_default();
                    // Standalone callers may pass a merged file that doesn't hold anything yet.
                    Ok(build_doc(&repo.git, rd(&b), rd(&l), rd(&r), String::new(), std::fs::read(&m).ok(), true))
                });
            }
        }
    }

    /// Takes a fresh load into the tab's own state, once.
    fn take_load(&mut self, loaded: &mut Loaded) {
        if std::mem::replace(&mut self.load_seen, true) {
            return;
        }
        self.disk_seen = loaded.disk.clone();
        self.clean_text = loaded.doc.render("ours", "theirs");
        if let Some(text) = loaded.raw.take() {
            self.clean_text = text.clone();
            self.raw_text = text;
            self.raw_mode = true;
        }
    }

    /// Says when what's on screen isn't a plain merge of the three versions.
    fn disk_notice(&mut self, ui: &mut Ui, loaded: &mut Loaded, pal: &Palette) {
        if loaded.disk_unreadable {
            ui.colored_label(pal.warn, "The file on disk isn't UTF-8 text, so it can't be shown here. Saving asks before replacing it.");
        }
        let Some(fresh) = loaded.fresh.clone() else { return };
        ui.horizontal_wrapped(|ui| {
            let why = if self.raw_mode { "The file's conflict markers aren't well formed, so it's open as plain text." } else { "The file on disk isn't a plain merge, so it's shown as it stands. Hand edits and earlier saves are kept." };
            ui.colored_label(pal.warn, why);
            if self.confirm_restart {
                ui.colored_label(pal.warn, "Start over? Saving then replaces what's on disk.");
                if crate::widgets::small_button(ui, "Start over").clicked() {
                    loaded.doc = fresh;
                    loaded.fresh = None;
                    self.raw_mode = false;
                    self.editing = None;
                    self.expanded.clear();
                    self.confirm_restart = false;
                }
                if crate::widgets::small_button(ui, "Keep the file's state").clicked() {
                    self.confirm_restart = false;
                }
            } else if crate::widgets::small_button(ui, "Start over from the three versions…").clicked() {
                self.confirm_restart = true;
            }
        });
    }

    /// The file changed behind this tab, so a save needs a decision.
    fn save_prompt(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &MergeDoc, pal: &Palette) {
        let Some(mark) = self.pending_save else { return };
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(pal.warn, "The file on disk has changed since this tab read it. Saving would replace that.");
            if crate::widgets::small_button(ui, "Replace the file").clicked() {
                self.pending_save = None;
                self.disk_seen = std::fs::read(self.target(cx)).ok();
                self.save(cx, doc, mark);
            }
            if crate::widgets::small_button(ui, "Reload from disk").clicked() {
                self.pending_save = None;
                self.reset_for_reload();
            }
            if crate::widgets::small_button(ui, "Keep this tab as it is").clicked() {
                self.pending_save = None;
            }
        });
    }

    fn reset_for_reload(&mut self) {
        self.started = false;
        // Its answers go in by position, into whatever document is showing by then.
        self.ai.stop();
        self.doc.value = None;
        self.editing = None;
        self.expanded.clear();
        self.raw_mode = false;
        self.saved = false;
        self.current = None;
        self.confirm_restart = false;
        self.pending_save = None;
    }

    fn target(&self, cx: &Cx) -> PathBuf {
        match &self.source {
            MergeSource::Repo(p) => cx.repo.root.join(p),
            MergeSource::Files { merged, .. } => merged.clone(),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal.clone();
        self.doc.poll();
        if !self.started {
            self.start(ui, cx);
        }
        self.track_conflict(ui, cx);
        self.sides = if cx.status().is_some_and(|s| matches!(s.op, RepoOp::Rebase | RepoOp::RebaseInteractive)) { ("upstream", "your commit") } else { ("ours", "theirs") };
        if let Some(e) = &self.doc.error {
            error_box(ui, e, &pal);
            return;
        }
        let Some(mut loaded) = self.doc.value.take() else {
            spinner_row(ui, "Loading the three versions…", &pal);
            return;
        };
        if self.resolved {
            ui.add_space(12.0);
            chip(ui, "This file is no longer in conflict", pal.good);
            self.after_resolved(ui, cx);
            self.doc.value = Some(loaded);
            return;
        }
        if (loaded.binary || loaded.missing_ours || loaded.missing_theirs)
            && let MergeSource::Repo(path) = &self.source {
                let path = path.clone();
                self.structural(ui, cx, &path, &loaded);
                self.doc.value = Some(loaded);
                return;
            }
        if loaded.binary {
            self.structural_files(ui, cx, &loaded);
            self.doc.value = Some(loaded);
            return;
        }
        self.take_load(&mut loaded);
        if self.auto_accept {
            loaded.doc.resolve_all(Resolution::Theirs);
            self.save(cx, &loaded.doc, true);
        }
        self.disk_notice(ui, &mut loaded, &pal);
        self.save_prompt(ui, cx, &loaded.doc, &pal);
        self.toolbar(ui, cx, &mut loaded.doc);
        ui.separator();
        if self.raw_mode {
            egui::ScrollArea::both().id_salt("merge-raw").auto_shrink([false, false]).show(ui, |ui| {
                ui.add(crate::widgets::text_area(&mut self.raw_text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).code_editor());
            });
        } else {
            self.panes(ui, cx, &mut loaded.doc);
        }
        self.doc.value = Some(loaded);
    }

    /// Notice when git moves on: the file gets resolved, or a later rebase step
    /// conflicts on it again with different versions, which must replace these.
    fn track_conflict(&mut self, ui: &Ui, cx: &Cx) {
        let MergeSource::Repo(path) = &self.source else { return };
        if self.checked_gen != cx.data.status_gen && !self.check.busy() {
            self.checked_gen = cx.data.status_gen;
            let (r, p) = (cx.repo.clone(), path.clone());
            self.check.spawn(ui.ctx(), move || -> Result<String, String> { Ok(r.unmerged_signature(&p)) });
        }
        if self.check.poll() {
            let now = self.check.value.take().unwrap_or_default();
            self.resolved = now.is_empty();
            let stale = self.doc.get().is_some_and(|l| l.signature != now);
            if !now.is_empty() && stale {
                self.reset_for_reload();
            }
        }
    }

    /// Standalone mergetool on content that can't be merged as text.
    fn structural_files(&mut self, ui: &mut Ui, cx: &mut Cx, loaded: &Loaded) {
        let pal = cx.pal.clone();
        let MergeSource::Files { local, remote, merged, .. } = &self.source else { return };
        ui.add_space(12.0);
        if !self.lfs_sides(ui, cx, loaded) {
            ui.label(RichText::new("This file is binary or isn't UTF-8 text, so it can't be merged line by line. Choose which version to keep.").color(pal.dim));
        }
        ui.add_space(8.0);
        let mut picked = None;
        ui.horizontal(|ui| {
            if ui.button("Keep local").clicked() {
                picked = Some(local.clone());
            }
            if ui.button("Keep remote").clicked() {
                picked = Some(remote.clone());
            }
            if ui.button("Cancel merge").clicked() {
                self.finished = Some(false);
            }
        });
        if let Some(src) = picked {
            match std::fs::copy(&src, merged) {
                Ok(_) => self.finished = Some(true),
                Err(e) => cx.error(format!("Could not write {}: {e}", merged.display())),
            }
        }
    }

    fn lfs_sides(&self, ui: &mut Ui, cx: &mut Cx, loaded: &Loaded) -> bool {
        if !loaded.lfs.iter().any(Option::is_some) { return false; }
        ui.strong("Git LFS conflict");
        for (name, pointer) in ["Base", self.sides.0, self.sides.1].into_iter().zip(&loaded.lfs) {
            if let Some(pointer) = pointer { super::lfs::object(ui, cx, name, pointer); }
        }
        ui.label("Choose a whole version to keep the object ID and size together.");
        if matches!(self.source, MergeSource::Repo(_)) && ui.button("Open Git LFS").clicked() {
            cx.open(Tab::lfs());
        }
        true
    }

    /// Conflicts with no three-way text to merge: delete/modify and binary.
    fn structural(&mut self, ui: &mut Ui, cx: &mut Cx, path: &str, l: &Loaded) {
        let pal = cx.pal.clone();
        ui.add_space(12.0);
        ui.heading(path);
        if !self.lfs_sides(ui, cx, l) {
            let msg = if l.binary {
                "This file is binary or isn't UTF-8 text, so it can't be merged line by line. Choose which version to keep."
            } else if l.missing_ours {
                "This file was deleted on the current branch and changed on the other. Choose what to do."
            } else {
                "This file was changed on the current branch and deleted on the other. Choose what to do."
            };
            ui.label(RichText::new(msg).color(pal.dim));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            // As from the Changes list: each of these throws away what the other side did.
            if !l.missing_ours && ui.button(format!("Keep {}…", self.sides.0)).clicked() {
                cx.confirm("Resolve conflict", &format!("Keep {} for {path}? Changes from the other side are discarded.", self.sides.0), "Keep", ops::checkout_conflict_side(path, false));
            }
            if !l.missing_theirs && ui.button(format!("Keep {}…", self.sides.1)).clicked() {
                cx.confirm("Resolve conflict", &format!("Keep {} for {path}? Changes from the other side are discarded.", self.sides.1), "Keep", ops::checkout_conflict_side(path, true));
            }
            if (l.missing_ours || l.missing_theirs) && ui.button("Delete the file…").clicked() {
                cx.confirm("Delete file", &format!("Resolve the conflict by deleting {path}?"), "Delete", ops::remove_conflicted(path));
            }
        });
    }

    fn conflict_indices(doc: &MergeDoc) -> Vec<usize> {
        doc.regions.iter().enumerate().filter(|(_, r)| matches!(r, Region::Conflict { .. })).map(|(i, _)| i).collect()
    }

    fn toolbar(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &mut MergeDoc) {
        let pal = cx.pal.clone();
        let unresolved = doc.unresolved_count();
        let total = doc.conflict_count();
        // The first row has where you are and how to finish, and stays one row.
        ui.horizontal(|ui| {
            if unresolved == 0 {
                chip(ui, &format!("All {} resolved", plural(total, "conflict", "conflicts")), pal.good);
            } else {
                chip(ui, &format!("{unresolved} of {} left in this file", plural(total, "conflict", "conflicts")), pal.warn);
            }
            self.file_progress(ui, cx);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if matches!(self.source, MergeSource::Files { .. }) && crate::widgets::small_button(ui, "Cancel merge").clicked() {
                    self.finished = Some(false);
                }
                if crate::widgets::small_button(ui, "Save with markers").on_hover_text("Write the file with conflict markers for what's left, and keep it unresolved, to finish it later or elsewhere").clicked() {
                    self.save(cx, doc, false);
                }
                let done = if self.raw_mode { !has_conflict_markers(&self.raw_text) } else { unresolved == 0 };
                let label = if matches!(self.source, MergeSource::Repo(_)) { "Save and mark resolved" } else { "Save and finish" };
                let b = egui::Button::new(RichText::new(label).color(if done { pal.on_accent } else { pal.faint })).fill(if done { pal.accent } else { pal.panel2 });
                if ui.add_enabled(done, b).on_disabled_hover_text("Resolve every conflict first").clicked() {
                    self.save(cx, doc, true);
                }
                if self.saved {
                    ui.label(RichText::new("Saved").small().color(pal.good));
                }
            });
        });
        // Wraps, as a narrow panel can't hold all these on one row.
        ui.horizontal_wrapped(|ui| {
            let indices = Self::conflict_indices(doc);
            if small_icon_button(ui, crate::chrome::icon::CARET_UP, "Previous conflict", "").clicked() && !indices.is_empty() {
                let at = self.current.map_or(indices.len() - 1, |c| (c + indices.len() - 1) % indices.len());
                self.current = Some(at);
                self.scroll_to = Some(indices[at]);
            }
            if small_icon_button(ui, crate::chrome::icon::CARET_DOWN, "Next conflict", "").clicked() && !indices.is_empty() {
                // The first press goes to the first conflict: nothing has been visited yet.
                let at = self.current.map_or(0, |c| (c + 1) % indices.len());
                self.current = Some(at);
                self.scroll_to = Some(indices[at]);
            }
            if unresolved > 0 && crate::widgets::small_button(ui, "Next unresolved").clicked() {
                let start = self.current.map_or(0, |i| i + 1);
                if let Some(at) = (start..start + indices.len()).map(|i| i % indices.len()).find(|&i| {
                    matches!(doc.regions[indices[i]], Region::Conflict { resolution: Resolution::Unresolved, .. })
                }) {
                    self.current = Some(at);
                    self.scroll_to = Some(indices[at]);
                }
            }
            ui.separator();
            if crate::widgets::small_button(ui, format!("All {}", self.sides.0)).on_hover_text(format!("Take {} for every conflict still open in this file. Nothing is written until you save.", self.sides.0)).clicked() {
                doc.resolve_all(Resolution::Ours);
            }
            if crate::widgets::small_button(ui, format!("All {}", self.sides.1)).on_hover_text(format!("Take {} for every conflict still open in this file. Nothing is written until you save.", self.sides.1)).clicked() {
                doc.resolve_all(Resolution::Theirs);
            }
            if self.ai.poll() {
                for (i, lines) in self.ai.value.take().unwrap_or_default() {
                    // Asked about open ones. One decided on since keeps that decision.
                    if let Some(Region::Conflict { resolution: resolution @ Resolution::Unresolved, .. }) = doc.regions.get_mut(i) {
                        *resolution = Resolution::Custom(lines);
                    }
                }
                if let Some(e) = self.ai.error.take() {
                    cx.error(e);
                }
            }
            if ui.add_enabled(!self.ai.busy() && unresolved > 0, egui::Button::new("Resolve with AI")).on_disabled_hover_text("No conflicts are left, or an answer is on its way.").on_hover_text("Proposes text for each open conflict. Nothing is saved until you review and save it.").clicked() {
                let cfg = cx.settings.ai.clone();
                let path = self.title();
                if cx.repo.ai_ignored(&path) {
                    cx.error(format!("Your AI ignore rules keep {path} out of AI requests, so it wasn't sent."));
                    return;
                }
                let open: Vec<(usize, String, String, String)> = doc.regions.iter().enumerate().filter_map(|(i, r)| match r {
                    Region::Conflict { base, ours, theirs, resolution: Resolution::Unresolved } => Some((i, plain_text(base), plain_text(ours), plain_text(theirs))),
                    _ => None,
                }).collect();
                self.ai.spawn(ui.ctx(), move || -> Result<Vec<(usize, Vec<String>)>, String> {
                    let key = gitem_core::cred::ai_key(cfg.provider.key_name());
                    let mut out = Vec::new();
                    for (i, b, o, t) in open {
                        let (s, u) = gitem_core::ai::conflict_prompt(&path, &b, &o, &t, &cfg.custom_instructions);
                        let reply = gitem_core::ai::complete(&cfg, key.as_deref(), &s, &u).map_err(|e| e.to_string())?;
                        // Left open for you when the model isn't confident.
                        if reply.trim() != gitem_core::ai::UNSURE {
                            out.push((i, util::split_lines(&gitem_core::ai::clean_message(&reply))));
                        }
                    }
                    Ok(out)
                });
            }
            if self.ai.busy() {
                ui.add(spinner(13.0));
            }
            if crate::widgets::small_button(ui, "Whitespace").on_hover_text("Auto-resolve conflicts that differ only in whitespace").clicked() {
                let n = doc.resolve_whitespace_only();
                cx.done(format!("Resolved {} that differed only in whitespace", plural(n, "conflict", "conflicts")));
            }
            toggle(ui, &mut self.show_base, "Base", "Also show the common ancestor: the file as it was before either side changed it");
            if ui.add(egui::Button::new("Edit text").selected(self.raw_mode)).on_hover_text("Edit the merged result as plain text").clicked() {
                self.toggle_raw(cx, doc);
            }
        });
    }

    /// Which file this is of those in conflict, and the way to the next.
    fn file_progress(&self, ui: &mut Ui, cx: &mut Cx) {
        let MergeSource::Repo(path) = &self.source else { return };
        let Some(st) = cx.status() else { return };
        let files: Vec<String> = st.conflicts().map(|e| e.path.clone()).collect();
        let Some(at) = files.iter().position(|f| f == path) else { return };
        if files.len() > 1 {
            ui.label(RichText::new(format!("File {} of {}", at + 1, files.len())).color(cx.pal.dim));
            let next = files[(at + 1) % files.len()].clone();
            if crate::widgets::small_button(ui, "Next file").on_hover_text(next.as_str()).clicked() {
                cx.open(Tab::merge(&next));
            }
        }
    }

    /// With this file done: on to the next one, or on with what was going on.
    fn after_resolved(&self, ui: &mut Ui, cx: &mut Cx) {
        let Some(st) = cx.data.status.get().cloned() else { return };
        ui.add_space(6.0);
        let left: Vec<String> = st.conflicts().map(|e| e.path.clone()).collect();
        if let Some(next) = left.first() {
            ui.label(RichText::new(format!("{} still in conflict.", plural(left.len(), "file", "files"))).color(cx.pal.dim));
            if ui.button(format!("Next file: {next}")).clicked() {
                cx.open(Tab::merge(next));
            }
            return;
        }
        match st.op {
            RepoOp::None => {}
            RepoOp::Merge => {
                ui.label(RichText::new("That was the last one. Commit the merge to finish it.").color(cx.pal.dim));
                if ui.button("Commit merge…").clicked() {
                    cx.open(Tab::changes());
                }
            }
            op => {
                if let Some(cmd) = op.command() {
                    ui.label(RichText::new("That was the last one.").color(cx.pal.dim));
                    if ui.button(format!("Continue {cmd}")).clicked() {
                        cx.run(ops::op_continue(cmd));
                    }
                }
            }
        }
    }

    /// Leaving plain editing keeps what was typed: the text becomes the document, its
    /// markers becoming conflicts again. Markers that make no sense stay here to be fixed.
    fn toggle_raw(&mut self, cx: &mut Cx, doc: &mut MergeDoc) {
        if !self.raw_mode {
            self.raw_text = doc.render("ours", "theirs");
            self.raw_mode = true;
            return;
        }
        if self.raw_text != doc.render("ours", "theirs") {
            match MergeDoc::from_marked_text(&self.raw_text, doc) {
                Some(edited) => {
                    *doc = edited;
                    self.editing = None;
                    self.expanded.clear();
                }
                None => {
                    cx.warn("The conflict markers aren't complete. Fix them to leave plain editing, so nothing typed is lost.");
                    return;
                }
            }
        }
        self.raw_mode = false;
    }

    fn save(&mut self, cx: &mut Cx, doc: &MergeDoc, mark: bool) {
        let text = if self.raw_mode { self.raw_text.clone() } else { doc.render("ours", "theirs") };
        let target = self.target(cx);
        // Someone may have edited the file since it was read. Never overwrite that unasked.
        if std::fs::read(&target).ok() != self.disk_seen {
            self.pending_save = Some(mark);
            return;
        }
        if let Err(e) = std::fs::write(&target, &text) {
            cx.error(format!("Could not write {}: {e}", target.display()));
            return;
        }
        self.disk_seen = Some(text.clone().into_bytes());
        self.clean_text = text;
        self.saved = true;
        match &self.source {
            MergeSource::Repo(p) => {
                if mark {
                    cx.run(ops::mark_resolved(p));
                }
            }
            MergeSource::Files { .. } => {
                if mark {
                    self.finished = Some(true);
                }
            }
        }
    }

    /// How far the panes' text can scroll sideways, for the document as it stands. It's only
    /// worked out again when the document changes: there can be many lines.
    fn widest_line(&mut self, doc: &MergeDoc) -> usize {
        let key = (doc.regions.len(), doc.unresolved_count(), self.editing.is_some());
        if self.widest.0 != key {
            let longest = |lines: &[String]| lines.iter().map(|l| shown_chars(plain(l))).max().unwrap_or(0);
            let widest = doc.regions.iter().map(|r| match r {
                Region::Stable(l) => longest(l),
                Region::Auto { lines, base, .. } | Region::Same { lines, base } => longest(lines).max(longest(base)),
                Region::Conflict { base, ours, theirs, resolution } => longest(base).max(longest(ours)).max(longest(theirs)).max(if let Resolution::Custom(lines) = resolution { longest(lines) } else { 0 }),
            });
            self.widest = (key, widest.max().unwrap_or(0));
        }
        self.widest.1
    }

    /// How far the panes' text is scrolled sideways.
    pub fn text_scroll(&self) -> f32 {
        self.text_x
    }

    /// The conflict last jumped to.
    pub fn current_conflict(&self) -> Option<usize> {
        self.current
    }

    /// Lay out one row of panes with synced vertical scrolling across regions.
    fn panes(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &mut MergeDoc) {
        let pal = cx.pal.clone();
        let font = cx.settings.editor_font_size;
        let row_h = (font * 1.45).ceil();
        let header_h = 26.0;
        let n_panes = if self.show_base { 4 } else { 3 };

        // The panes keep their share of the width, so all sides stay in view together. A long
        // line scrolls inside its pane, all of them together, by sideways wheel or the bar.
        let char_w = ui.fonts_mut(|fx| fx.glyph_width(&mono(font), 'm'));
        let widest = self.widest_line(doc);
        let share = (ui.available_width() - 8.0) / n_panes as f32;
        let max_x = (widest as f32 * char_w + 24.0 - share).max(0.0);
        self.text_x = self.text_x.clamp(0.0, max_x);
        if max_x > 0.0 {
            egui::Panel::bottom(ui.scope_id().with("merge-x")).resizable(false).show_separator_line(false).show(ui, |ui| {
                // A floating bar only shows while the pointer is over its area, and this area is
                // only the bar: it must be drawn all the time to be found at all.
                let s = &mut ui.spacing_mut().scroll;
                s.floating = false;
                s.bar_width = 8.0;
                s.bar_inner_margin = 2.0;
                // A solid bar is drawn at full strength, so in the text's colour it was the
                // brightest thing in the view. A button's fill is there at rest and no louder
                // than the rest, and lights up under the pointer as buttons do.
                s.foreground_color = false;
                let w = ui.available_width();
                let out = egui::ScrollArea::horizontal().id_salt("merge-x-bar").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).horizontal_scroll_offset(self.text_x).show(ui, |ui| {
                    ui.allocate_exact_size(vec2(w + max_x, 0.0), Sense::hover());
                });
                self.text_x = out.state.clamped_offset().x;
            });
        }
        if ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            self.text_x = (self.text_x - ui.input(|i| i.smooth_scroll_delta.x)).clamp(0.0, max_x);
        }

        let total_w = ui.available_width();
        let (hdr, _) = ui.allocate_exact_size(vec2(total_w, 20.0), Sense::hover());
        let pane_w = (total_w - 8.0) / n_panes as f32;
        let (left, right) = if self.sides.0 == "ours" { ("OURS (current)", "THEIRS (incoming)") } else { ("UPSTREAM (rebasing onto)", "YOUR COMMIT (being rebased)") };
        let names: Vec<&str> = if self.show_base { vec![left, "BASE", "RESULT", right] } else { vec![left, "RESULT", right] };
        for (i, n) in names.iter().enumerate() {
            paint_text(ui, Rect::from_min_size(pos2(hdr.left() + i as f32 * pane_w + 6.0, hdr.top()), vec2(pane_w, 20.0)), n, prop(11.0), pal.dim);
        }

        // Region heights so we can virtualise and jump.
        let heights: Vec<f32> = doc.regions.iter().enumerate().map(|(i, r)| self.region_height(i, r, row_h, header_h)).collect();
        let mut sa = egui::ScrollArea::vertical().id_salt("merge-panes").auto_shrink([false, false]);
        if let Some(t) = self.scroll_to.take() {
            sa = sa.vertical_scroll_offset(heights[..t.min(heights.len())].iter().sum::<f32>());
        }
        let total_h: f32 = heights.iter().sum();
        sa.show_viewport(ui, |ui, vp| {
            ui.set_min_size(vec2(total_w - 8.0, total_h));
            let origin = ui.min_rect().min;
            let mut y = 0.0;
            for i in 0..doc.regions.len() {
                let h = heights[i];
                if y + h >= vp.top() && y <= vp.bottom() {
                    let rect = Rect::from_min_size(pos2(origin.x, origin.y + y), vec2(pane_w * n_panes as f32, h));
                    self.region_ui(ui, cx, doc, i, rect, pane_w, row_h, header_h, font, &pal);
                }
                y += h;
            }
        });
    }

    fn collapsed(&self, i: usize, r: &Region) -> bool {
        matches!(r, Region::Stable(l) if l.len() > COLLAPSE_CONTEXT * 2 + 1) && !self.expanded.contains(&i)
    }

    fn region_height(&self, i: usize, r: &Region, row_h: f32, header_h: f32) -> f32 {
        match r {
            Region::Stable(l) => {
                if self.collapsed(i, r) {
                    row_h * (COLLAPSE_CONTEXT * 2 + 1) as f32
                } else {
                    row_h * l.len() as f32
                }
            }
            Region::Auto { lines, base, .. } | Region::Same { lines, base } => row_h * lines.len().max(base.len()).max(1) as f32,
            Region::Conflict { base, ours, theirs, resolution } => {
                let result: usize = resolved_parts(base, ours, theirs, resolution).iter().map(|s| s.len()).sum();
                let mut n = ours.len().max(theirs.len()).max(result).max(1);
                if self.show_base {
                    n = n.max(base.len());
                }
                if let Some((e, t)) = &self.editing
                    && *e == i {
                        n = n.max(t.lines().count() + 2);
                    }
                header_h + row_h * n as f32 + 4.0
            }
        }
    }

    fn pane_rect(&self, rect: Rect, pane_w: f32, idx: usize) -> Rect {
        Rect::from_min_size(pos2(rect.left() + idx as f32 * pane_w, rect.top()), vec2(pane_w - 2.0, rect.height()))
    }

    #[allow(clippy::too_many_arguments)]
    fn region_ui(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &mut MergeDoc, i: usize, rect: Rect, pane_w: f32, row_h: f32, header_h: f32, font: f32, pal: &Palette) {
        let (o_idx, b_idx, r_idx, t_idx) = if self.show_base { (0, Some(1), 2, 3) } else { (0, None, 1, 2) };
        let collapsed = self.collapsed(i, &doc.regions[i]);
        match &mut doc.regions[i] {
            Region::Stable(lines) => {
                let shown: Vec<(Option<usize>, &str)> = if collapsed {
                    let n = lines.len();
                    let mut v: Vec<(Option<usize>, &str)> = lines[..COLLAPSE_CONTEXT].iter().enumerate().map(|(k, l)| (Some(k), plain(l))).collect();
                    v.push((None, ""));
                    v.extend(lines[n - COLLAPSE_CONTEXT..].iter().enumerate().map(|(k, l)| (Some(k), plain(l))));
                    v
                } else {
                    lines.iter().enumerate().map(|(k, l)| (Some(k), plain(l))).collect()
                };
                let hidden = lines.len().saturating_sub(COLLAPSE_CONTEXT * 2);
                // An open region can be most of a large file, in up to four panes.
                let clip = ui.clip_rect();
                for (row, (marker, text)) in shown.iter().enumerate() {
                    let y = rect.top() + row as f32 * row_h;
                    if y + row_h < clip.top() || y > clip.bottom() {
                        continue;
                    }
                    if marker.is_none() {
                        let r = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), row_h));
                        let resp = ui.interact(r, ui.scope_id().with(("expand", i)), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{hidden} unchanged lines")));
                        ui.painter().rect_filled(r, 0.0, if resp.hovered() { pal.hover } else { pal.panel2 });
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, format!("{} {hidden} unchanged lines (click to show)", crate::chrome::icon::DOTS_THREE), prop(11.0), pal.dim);
                        if resp.clicked() {
                            self.expanded.push(i);
                        }
                        continue;
                    }
                    for idx in 0..(if self.show_base { 4 } else { 3 }) {
                        let pr = self.pane_rect(rect, pane_w, idx);
                        pane_text(ui, Rect::from_min_size(pos2(pr.left() + 6.0, y), vec2(pr.width() - 8.0, row_h)), text, font, pal.dim, self.text_x);
                    }
                }
            }
            Region::Auto { lines, base, from_theirs } => {
                let source_idx = if *from_theirs { t_idx } else { o_idx };
                let other_idx = if *from_theirs { o_idx } else { t_idx };
                let fill = if *from_theirs { pal.series[6].gamma_multiply(0.14) } else { pal.series[0].gamma_multiply(0.14) };
                for idx in [source_idx, r_idx] {
                    let pr = self.pane_rect(rect, pane_w, idx);
                    ui.painter().rect_filled(pr, 0.0, fill);
                    lines_at(ui, pr, lines, row_h, font, pal.text, self.text_x);
                }
                lines_at(ui, self.pane_rect(rect, pane_w, other_idx), base, row_h, font, pal.dim, self.text_x);
                if let Some(bi) = b_idx {
                    lines_at(ui, self.pane_rect(rect, pane_w, bi), base, row_h, font, pal.dim, self.text_x);
                }
            }
            Region::Same { lines, base } => {
                for idx in [o_idx, r_idx, t_idx] {
                    let pr = self.pane_rect(rect, pane_w, idx);
                    ui.painter().rect_filled(pr, 0.0, pal.good.gamma_multiply(0.1));
                    lines_at(ui, pr, lines, row_h, font, pal.text, self.text_x);
                }
                if let Some(bi) = b_idx {
                    lines_at(ui, self.pane_rect(rect, pane_w, bi), base, row_h, font, pal.dim, self.text_x);
                }
            }
            Region::Conflict { base, ours, theirs, resolution } => {
                let unresolved = *resolution == Resolution::Unresolved;
                ui.painter().rect_stroke(rect.shrink(0.5), 2.0, Stroke::new(1.0, if unresolved { pal.warn } else { pal.good.gamma_multiply(0.7) }), egui::StrokeKind::Inside);
                let body = Rect::from_min_max(pos2(rect.left(), rect.top() + header_h), rect.max);
                let fill = if unresolved { pal.conflict_bg } else { Color32::TRANSPARENT };
                let (op, tp) = (self.pane_rect(body, pane_w, o_idx), self.pane_rect(body, pane_w, t_idx));
                ui.painter().rect_filled(op, 0.0, fill);
                ui.painter().rect_filled(tp, 0.0, fill);
                lines_at(ui, op, ours, row_h, font, pal.text, self.text_x);
                lines_at(ui, tp, theirs, row_h, font, pal.text, self.text_x);
                if let Some(bi) = b_idx {
                    lines_at(ui, self.pane_rect(body, pane_w, bi), base, row_h, font, pal.dim, self.text_x);
                }

                // Toolbar for this conflict.
                let hdr = Rect::from_min_size(rect.min + vec2(4.0, 2.0), vec2(rect.width() - 8.0, header_h - 4.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(hdr).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let c = &mut child;
                c.style_mut().spacing.button_padding = vec2(5.0, 1.0);
                let mut set = |res: Resolution| *resolution = res;
                let (a, b) = self.sides;
                if crate::widgets::small_button(c, format!("Take {a}")).clicked() {
                    set(Resolution::Ours);
                }
                if crate::widgets::small_button(c, format!("Take {b}")).clicked() {
                    set(Resolution::Theirs);
                }
                let cap = |s: &str| -> String { s.chars().take(1).flat_map(char::to_uppercase).chain(s.chars().skip(1)).collect() };
                if crate::widgets::small_button(c, format!("{} + {b}", cap(a))).clicked() {
                    set(Resolution::OursThenTheirs);
                }
                if crate::widgets::small_button(c, format!("{} + {a}", cap(b))).clicked() {
                    set(Resolution::TheirsThenOurs);
                }
                if crate::widgets::small_button(c, "Base").clicked() {
                    set(Resolution::Base);
                }
                if crate::widgets::small_button(c, "Edit").clicked() {
                    let cur = resolved_parts(base, ours, theirs, resolution).into_iter().filter(|part| !part.is_empty()).map(plain_text).collect::<Vec<_>>().join("\n");
                    self.editing = Some((i, cur));
                }
                if !unresolved && crate::widgets::small_button(c, "Undo").clicked() {
                    *resolution = Resolution::Unresolved;
                    self.editing = None;
                }

                // Result pane.
                let rp = self.pane_rect(body, pane_w, r_idx);
                let editing_here = self.editing.as_ref().is_some_and(|(e, _)| *e == i);
                if editing_here {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rp.shrink(2.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    let mut done = false;
                    if let Some((_, text)) = &mut self.editing {
                        let te = crate::widgets::text_area(text).font(mono(font)).desired_width(rp.width() - 8.0).desired_rows(1).frame(egui::Frame::NONE);
                        child.add(te);
                        child.horizontal(|ui| {
                            done = crate::widgets::small_button(ui, "Apply").clicked();
                        });
                    }
                    if done
                        && let Some((_, text)) = self.editing.take() {
                            *resolution = Resolution::Custom(util::split_lines(&text));
                        }
                } else if unresolved {
                    ui.painter().text(rp.center(), egui::Align2::CENTER_CENTER, "Choose a resolution above", prop(12.0), pal.warn);
                } else {
                    ui.painter().rect_filled(rp, 0.0, pal.good.gamma_multiply(0.08));
                    let mut area = rp;
                    for part in resolved_parts(base, ours, theirs, resolution) {
                        lines_at(ui, area, part, row_h, font, pal.text, self.text_x);
                        area.min.y += part.len() as f32 * row_h;
                    }
                }
                let _ = cx;
            }
        }
    }
}

/// One line, moved left by how far the panes are scrolled and kept inside its own pane.
fn pane_text(ui: &Ui, r: Rect, text: &str, font: f32, color: Color32, scroll_x: f32) {
    ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).text(pos2(r.left() - scroll_x, r.center().y), egui::Align2::LEFT_CENTER, text, mono(font), color);
}

#[allow(clippy::too_many_arguments)]
fn lines_at(ui: &Ui, pane: Rect, lines: &[String], row_h: f32, font: f32, color: Color32, scroll_x: f32) {
    // Only those on screen: an open region can be most of a large file, in up to four panes.
    let clip = ui.clip_rect();
    let first = (((clip.top() - pane.top()) / row_h).floor().max(0.0) as usize).min(lines.len());
    let last = (((clip.bottom() - pane.top()) / row_h).ceil().max(0.0) as usize).clamp(first, lines.len());
    for (k, l) in lines.iter().enumerate().take(last).skip(first) {
        let y = pane.top() + k as f32 * row_h;
        pane_text(ui, Rect::from_min_size(pos2(pane.left() + 6.0, y), vec2(pane.width() - 8.0, row_h)), plain(l), font, color, scroll_x);
    }
}

/// Borrow both halves of a combined resolution for layout and drawing.
fn resolved_parts<'a>(base: &'a [String], ours: &'a [String], theirs: &'a [String], res: &'a Resolution) -> [&'a [String]; 2] {
    match res {
        Resolution::Unresolved => [&[], &[]],
        Resolution::Ours => [ours, &[]],
        Resolution::Theirs => [theirs, &[]],
        Resolution::OursThenTheirs => [ours, theirs],
        Resolution::TheirsThenOurs => [theirs, ours],
        Resolution::Base => [base, &[]],
        Resolution::Custom(c) => [c, &[]],
    }
}
