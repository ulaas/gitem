//! Left sidebar: trees of commits, branches, remotes, tags, stashes, worktrees,
//! contributors, and submodules, or the repository's files.
use std::collections::HashMap;

use egui::{RichText, Sense, Ui, pos2, vec2};
use gitem_core::model::*;
use gitem_core::ops;

use std::collections::HashSet;

use crate::action::Cx;
use crate::data::Refs;
use crate::forms;
use crate::menus;
use crate::task::Task;
use crate::views::Tab;
use crate::widgets::*;

pub struct Sidebar {
    /// Branches picked with Ctrl+click.
    picked: std::collections::BTreeSet<String>,
    /// Branch folders folded away.
    closed_folders: HashSet<String>,
    filter: String,
    commits: Task<Vec<Commit>>,
    commits_gen: Option<u64>,
    files: crate::views::filetree::FilesView,
    /// The Search view is showing, in place of the others.
    searching: bool,
    find: crate::views::find::FindView,
    contributors: Task<Vec<Contributor>>,
    contributors_gen: Option<u64>,
    commits_limit: usize,
    contributors_shown: usize,
    /// Commits a branch is missing from its upstream, and the reverse, by branch.
    tracking: HashMap<String, Tracking>,
    /// Branches opened or closed by hand. Otherwise, only the current branch starts open if
    /// something is incoming: each open branch runs git for its commits.
    expanded: HashMap<String, bool>,
    /// Bumped when `expanded` changes.
    expanded_gen: u64,
    lists: Option<Lists>,
    /// The row clicked last, which stays lit. One of `row_key`'s.
    clicked: Option<egui::Id>,
    /// The branch every local one is counted against, by name and whether it's a remote one.
    /// None at first: counting runs git, and most of the time nobody's asking.
    compare: Option<(String, bool)>,
    /// Whether `compare` has been read from the settings, once for this repository.
    compare_read: bool,
    /// What `compare_counts` was counted against: the commit, and `refs_gen` then.
    compare_key: Option<(String, u64)>,
    /// Each local branch's (ahead, behind) of the compared one.
    compare_counts: Task<HashMap<String, (u32, u32)>>,
}

/// What a row is known by once it's been clicked. A commit listed in two places is two rows,
/// so `key` says where as well as what.
fn row_key(key: impl std::hash::Hash + std::fmt::Debug) -> egui::Id {
    egui::Id::new(("sidebar clicked", key))
}

/// What's listed, by position in the refs. Worked out when the refs, the filter or what's
/// open changes, not per frame: this is what thousands of refs cost.
/// Right on a focused row means open it and Left close it, so they don't also go looking for
/// something beside it to focus. Up and Down are left to egui, which moves focus.
fn side_key(ui: &Ui, row: &egui::Response) -> Option<bool> {
    if !row.has_focus() {
        return None;
    }
    ui.memory_mut(|m| m.set_focus_lock_filter(row.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
    ui.input(|i| if i.key_pressed(egui::Key::ArrowRight) { Some(true) } else if i.key_pressed(egui::Key::ArrowLeft) { Some(false) } else { None })
}

/// One row of the local branches, which `/` in their names makes a tree of.
#[derive(Debug, Clone, PartialEq)]
enum BranchLine {
    Folder { path: String, label: String, depth: usize, count: usize, open: bool },
    /// A position in the refs' branches, and the part of the name left to show.
    Branch { at: usize, label: String, depth: usize },
}

/// Lays out branches as a tree, keeping their order. It takes two to make a folder, so a lone
/// `fix/typo` stays on one row. With `all_open`, as while filtering, closed folders don't count.
fn branch_tree(branches: &[(usize, &str)], closed: &HashSet<String>, all_open: bool) -> Vec<BranchLine> {
    branch_tree_in("", branches, closed, all_open)
}

/// A remote's branches, without the remote's name, as the same tree. Its folders are kept
/// apart from the local ones by a `:` (which no ref name can hold), so `origin`'s `ulas`
/// folder opens and closes on its own.
fn remote_tree(remote: &str, branches: &[(usize, &str)], closed: &HashSet<String>, all_open: bool) -> Vec<BranchLine> {
    branch_tree_in(&format!(":{remote}/"), branches, closed, all_open)
}

/// The rows with an open branch in them: those are drawn in full, the rest only on screen.
fn opened_rows(lines: &[BranchLine], is_open: impl Fn(usize) -> bool) -> Vec<usize> {
    lines.iter().enumerate().filter(|(_, l)| matches!(l, BranchLine::Branch { at, .. } if is_open(*at))).map(|(i, _)| i).collect()
}

fn branch_tree_in(root: &str, branches: &[(usize, &str)], closed: &HashSet<String>, all_open: bool) -> Vec<BranchLine> {
    fn walk(items: &[(usize, &str)], prefix: &str, depth: usize, closed: &HashSet<String>, all_open: bool, out: &mut Vec<BranchLine>) {
        let top = |name: &'_ str| name.split_once('/').map(|(t, _)| t.to_string());
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (_, name) in items {
            if let Some(t) = top(name) {
                *counts.entry(t).or_default() += 1;
            }
        }
        let mut done: HashSet<String> = HashSet::new();
        for (at, name) in items {
            match top(name).filter(|t| counts[t] >= 2) {
                None => out.push(BranchLine::Branch { at: *at, label: (*name).to_string(), depth }),
                Some(t) => {
                    if !done.insert(t.clone()) {
                        continue;
                    }
                    let inside: Vec<(usize, &str)> = items.iter().filter_map(|(i, n)| Some((*i, n.strip_prefix(t.as_str())?.strip_prefix('/')?))).collect();
                    let path = format!("{prefix}{t}");
                    let open = all_open || !closed.contains(&path);
                    out.push(BranchLine::Folder { path: path.clone(), label: t.clone(), depth, count: inside.len(), open });
                    if open {
                        walk(&inside, &format!("{path}/"), depth + 1, closed, all_open, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(branches, root, 0, closed, all_open, &mut out);
    out
}

/// Git refuses to delete these.
fn can_pick(b: &Branch) -> bool {
    !b.is_current && b.worktree.is_none()
}

struct Lists {
    /// What the positions below are positions in. Kept, and compared by identity, since not
    /// every change to it bumps `refs_gen`: adding a remote doesn't.
    refs: std::sync::Arc<Refs>,
    key: (String, u64),
    /// How many local branches match, what shows of them, and which of those rows are open.
    branch_count: usize,
    lines: Vec<BranchLine>,
    open_lines: Vec<usize>,
    /// For each remote, its rows and which of them are open.
    remotes: Vec<(Vec<BranchLine>, Vec<usize>)>,
    tags: Vec<usize>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self { picked: Default::default(), closed_folders: Default::default(), filter: String::new(), commits: Task::default(), commits_gen: None, files: Default::default(), searching: false, find: crate::views::find::FindView::compact(), contributors: Task::default(), contributors_gen: None, commits_limit: COMMITS_PAGE, contributors_shown: CONTRIBUTORS_PAGE, tracking: HashMap::new(), expanded: HashMap::new(), expanded_gen: 0, lists: None, clicked: None, compare: None, compare_read: false, compare_key: None, compare_counts: Task::default() }
    }
}

struct Tracking {
    refs_gen: Option<u64>,
    incoming: Task<Vec<Commit>>,
    outgoing: Task<Vec<Commit>>,
    commits: Task<Vec<Commit>>,
    incoming_limit: usize,
    outgoing_limit: usize,
    commits_limit: usize,
}

impl Default for Tracking {
    fn default() -> Self {
        Self { refs_gen: None, incoming: Task::default(), outgoing: Task::default(), commits: Task::default(), incoming_limit: TRACKING_PAGE, outgoing_limit: TRACKING_PAGE, commits_limit: BRANCH_PAGE }
    }
}

const ROW: f32 = 22.0;
const SECTION_ROW: f32 = 28.0;
const COMMITS_PAGE: usize = 100;
const CONTRIBUTORS_PAGE: usize = 100;
/// How many incoming or outgoing commits a branch lists at a time.
const TRACKING_PAGE: usize = 50;
/// How many of its own commits an open branch lists at a time.
const BRANCH_PAGE: usize = 20;

impl Sidebar {
    /// Shows the Search view, looking for this, perhaps only in a folder.
    pub fn find_in_files(&mut self, text: Option<String>, folder: Option<String>) {
        self.searching = true;
        self.find.seed(text, folder);
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        use crate::views::filetree::SideView;
        let p = cx.pal.clone();
        let now = if self.searching { SideView::Search } else if cx.settings.sidebar_files { SideView::Files } else { SideView::Repository };
        if let Some(view) = crate::views::filetree::view_switch(ui, now, &p) {
            self.searching = view == SideView::Search;
            if view == SideView::Search {
                self.find.seed(None, None);
            } else {
                let files = view == SideView::Files;
                cx.out.push(crate::action::Action::Settings(Box::new(move |s| s.sidebar_files = files)));
            }
        }
        if self.searching {
            self.find.ui(ui, cx);
            return;
        }
        if cx.settings.sidebar_files {
            self.files.ui(ui, cx);
            return;
        }
        self.commits.poll();
        self.contributors.poll();
        self.compare_counts.poll();
        for t in self.tracking.values_mut() {
            t.incoming.poll();
            t.outgoing.poll();
            t.commits.poll();
        }
        ui.add_space(2.0);
        ui.add(crate::widgets::input(&mut self.filter).hint_text("Filter branches, tags, and more…").desired_width(f32::INFINITY));
        ui.add_space(2.0);
        // Nothing below means anything until git has answered: a list that's empty because
        // nobody knows yet mustn't look like a repository with no branches.
        if !cx.data.refs_known() {
            match &cx.data.refs.error {
                Some(e) => {
                    error_box(ui, &format!("Git couldn't read the branches and tags:\n{e}"), &p);
                    if ui.button("Try again").clicked() {
                        cx.out.push(crate::action::Action::Retry);
                    }
                }
                None => spinner_row(ui, "Reading branches and tags…", &p),
            }
            return;
        }
        for problem in cx.data.refs.get().map(|r| r.problems.as_slice()).unwrap_or_default() {
            error_box(ui, problem, &p);
        }
        self.update_lists(cx);
        egui::ScrollArea::vertical().id_salt("sidebar").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.current_commits(ui, cx);
            self.branches(ui, cx);
            self.remotes(ui, cx);
            self.tags(ui, cx);
            self.stashes(ui, cx);
            self.worktrees(ui, cx);
            self.contributor_list(ui, cx);
            self.submodules(ui, cx);
        });
    }

    fn matches(&self, s: &str) -> bool {
        self.filter.is_empty() || s.to_lowercase().contains(&self.filter.to_lowercase())
    }

    fn is_open(&self, b: &Branch) -> bool {
        self.expanded.get(&b.name).copied().unwrap_or(b.is_current && !b.upstream_gone && b.upstream.is_some() && b.behind > 0)
    }

    fn update_lists(&mut self, cx: &Cx) {
        let Some(refs) = cx.data.refs.value.clone() else { return };
        let key = (self.filter.clone(), self.expanded_gen);
        if self.lists.as_ref().is_some_and(|l| l.key == key && std::sync::Arc::ptr_eq(&l.refs, &refs)) {
            return;
        }
        let needle = self.filter.to_lowercase();
        let hit = |s: &str| needle.is_empty() || s.to_lowercase().contains(&needle);
        let is_open = |at: usize| self.is_open(&refs.branches[at]);
        let local: Vec<(usize, &str)> = refs.branches.iter().enumerate().filter(|(_, b)| !b.is_remote && hit(&b.name)).map(|(i, b)| (i, b.name.as_str())).collect();
        let branch_count = local.len();
        let lines = branch_tree(&local, &self.closed_folders, !needle.is_empty());
        let open_lines = opened_rows(&lines, is_open);
        let remotes = refs.remotes.iter().map(|r| {
            let prefix = format!("{}/", r.name);
            let list: Vec<(usize, &str)> = refs.branches.iter().enumerate().filter(|(_, b)| b.is_remote && hit(&b.name)).filter_map(|(i, b)| Some((i, b.name.strip_prefix(&prefix)?))).collect();
            let lines = remote_tree(&r.name, &list, &self.closed_folders, !needle.is_empty());
            let open = opened_rows(&lines, is_open);
            (lines, open)
        }).collect();
        let tags = refs.tags.iter().enumerate().filter(|(_, t)| hit(&t.name)).map(|(i, _)| i).collect();
        self.lists = Some(Lists { refs, key, branch_count, lines, open_lines, remotes, tags });
    }

    /// The listed branches. Closed ones are all one height, so only those on screen are drawn.
    /// An open one is as tall as what it holds, so those are always drawn.
    fn branch_lines(&mut self, ui: &mut Ui, cx: &mut Cx, refs: &Refs, lines: &[BranchLine], open: &[usize]) {
        let mut from = 0;
        for &at in open.iter().chain(std::iter::once(&lines.len())) {
            visible_rows(ui, ROW, at - from, |ui, range| {
                for i in range {
                    self.branch_line(ui, cx, refs, &lines[from + i]);
                }
            });
            if at < lines.len() {
                self.branch_line(ui, cx, refs, &lines[at]);
            }
            from = at + 1;
        }
    }

    fn current_commits(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let branch = cx.current_branch().unwrap_or_else(|| "HEAD".into());
        section(ui, "sb-commits", crate::chrome::icon::GIT_COMMIT, p.series[0], "Commits", &branch, false, &[], &p, |ui| {
            if self.commits_gen != Some(cx.data.refs_gen) {
                self.commits_gen = Some(cx.data.refs_gen);
                let r = cx.repo.clone();
                let limit = self.commits_limit;
                self.commits.spawn(ui.ctx(), move || r.log(&LogQuery { revs: vec!["HEAD".into()], limit, ..Default::default() }));
            }
            if let Some(list) = self.commits.value.take() {
                for c in &list {
                    if !self.matches(&c.subject) {
                        continue;
                    }
                    let key = row_key(("commit", &c.sha));
                    let (rect, resp) = row(ui, ROW, self.clicked == Some(key), &p);
                    paint_avatar(ui, pos2(rect.left() + 12.0, rect.center().y), 7.0, &c.author_name, &c.author_email, &p, cx.settings.gravatar);
                    paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(24.0, 0.0), rect.max), &c.subject, prop(12.5), p.text);
                    let resp = resp.on_hover_ui(|ui| commit_card(ui, &c.sha, &c.author_name, &c.author_email, c.author_time, &c.subject, &p, cx.settings.gravatar));
                    if resp.clicked() {
                        self.clicked = Some(key);
                        cx.inspect(&c.sha);
                    }
                    resp.context_menu(|ui| menus::commit_menu(ui, cx, c));
                }
                if list.len() >= self.commits_limit && load_more_row(ui, COMMITS_PAGE, None, self.commits.busy()) {
                    self.commits_limit += COMMITS_PAGE;
                    self.commits_gen = None;
                }
                self.commits.value = Some(list);
            }
        });
    }

    fn branches(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let Some(lists) = self.lists.take() else { return };
        let refs = lists.refs.clone();
        self.picked_bar(ui, cx, &refs);
        let action = section(ui, "sb-branches", crate::chrome::icon::GIT_BRANCH, p.series[0], "Branches", &lists.branch_count.to_string(), true, &[(crate::chrome::icon::PLUS, "New branch")], &p, |ui| {
            self.compare_row(ui, cx, &refs);
            self.branch_lines(ui, cx, &refs, &lists.lines, &lists.open_lines);
        });
        self.lists = Some(lists);
        if action.is_some() {
            cx.form(forms::new_branch(None));
        }
    }

    /// Picks a branch to count every local one against, and counts. Nothing's picked at first.
    fn compare_row(&mut self, ui: &mut Ui, cx: &mut Cx, refs: &Refs) {
        let p = cx.pal.clone();
        let is = |b: &Branch, c: &(String, bool)| b.name == c.0 && b.is_remote == c.1;
        let key = cx.repo.root.to_string_lossy().replace('\\', "/");
        if !std::mem::replace(&mut self.compare_read, true) {
            self.compare = cx.settings.branch_compare.get(&key).and_then(|r| compare_from_ref(r));
        }
        // One that's been deleted isn't compared with any more.
        let target = self.compare.as_ref().and_then(|c| refs.branches.iter().find(|b| is(b, c)));
        if target.is_none() {
            self.compare = None;
        }
        let sha = target.map(|b| b.sha.clone());
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Compare with").size(12.5).color(p.dim));
            let shown = self.compare.as_ref().map_or("Nothing", |c| c.0.as_str()).to_string();
            let mut pick = None;
            let combo = egui::ComboBox::from_id_salt("sb-compare").icon(crate::widgets::combo_caret).selected_text(shown).width((ui.available_width() - 8.0).max(80.0)).height(400.0).show_ui(ui, |ui| {
                if ui.selectable_label(self.compare.is_none(), "Nothing").clicked() {
                    pick = Some(None);
                }
                // Local ones first, then each remote's.
                for b in refs.branches.iter().filter(|b| !b.is_remote).chain(refs.branches.iter().filter(|b| b.is_remote)) {
                    let on = self.compare.as_ref().is_some_and(|c| is(b, c));
                    if ui.selectable_label(on, &b.name).clicked() {
                        pick = Some(Some((b.name.clone(), b.is_remote)));
                    }
                }
            });
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Compare branches with"));
            combo.response.on_hover_text("Count each local branch's commits against this one: ↑ what it has that this hasn't, ↓ what this has that it hasn't");
            if let Some(c) = pick {
                let stored = c.as_ref().map(compare_to_ref);
                let repo = key.clone();
                cx.out.push(crate::action::Action::Settings(Box::new(move |s| match stored {
                    Some(r) => {
                        s.branch_compare.insert(repo, r);
                    }
                    None => {
                        s.branch_compare.remove(&repo);
                    }
                })));
                self.compare = c;
            }
        });
        let counted = sha.map(|s| (s, cx.data.refs_gen));
        if counted != self.compare_key {
            // Another branch: the old counts would be wrong for it. The same one, moved or
            // refreshed: they stay until the new ones come.
            if counted.as_ref().map(|k| &k.0) != self.compare_key.as_ref().map(|k| &k.0) {
                self.compare_counts.stop();
                self.compare_counts.value = None;
            }
            self.compare_key = counted.clone();
            if let Some((sha, _)) = counted {
                let r = cx.repo.clone();
                self.compare_counts.spawn(ui.ctx(), move || r.ahead_behind_each(&sha).map(|v| v.into_iter().collect::<HashMap<_, _>>()));
            }
        }
    }

    /// What's picked with Ctrl+click, and the one thing to do with it. Only there while there is any.
    fn picked_bar(&mut self, ui: &mut Ui, cx: &mut Cx, refs: &Refs) {
        // What's been deleted, or has become current, drops out by itself.
        self.picked.retain(|n| refs.branches.iter().any(|b| !b.is_remote && b.name == *n && can_pick(b)));
        if self.picked.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if crate::widgets::small_button(ui, format!("Delete {}…", plural(self.picked.len(), "branch", "branches"))).clicked() {
                let names: Vec<String> = self.picked.iter().cloned().collect();
                cx.out.push(crate::views::prune::delete_picked(cx.repo.clone(), names, cx.data.base_branch(), cx.settings.confirm_destructive));
                self.picked.clear();
            }
            if crate::widgets::small_button(ui, "Clear").on_hover_text("Stop picking. Nothing is changed.").clicked() {
                self.picked.clear();
            }
        });
    }

    fn branch_line(&mut self, ui: &mut Ui, cx: &mut Cx, refs: &Refs, line: &BranchLine) {
        let depth = match line {
            BranchLine::Folder { depth, .. } | BranchLine::Branch { depth, .. } => *depth,
        };
        let mut at = ui.available_rect_before_wrap();
        at.min.x += depth as f32 * 12.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| match line {
            BranchLine::Branch { at, label, .. } => self.branch_row(ui, cx, &refs.branches[*at], label),
            BranchLine::Folder { path, label, count, open, .. } => {
                let p = cx.pal.clone();
                let (rect, resp) = keyed_row(ui, ROW, false, &p, ("sidebar folder", path));
                let name = format!("{} folder {}", if *open { "Close" } else { "Open" }, path.trim_start_matches(':'));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
                let glyph = if *open { crate::chrome::icon::CARET_DOWN } else { crate::chrome::icon::CARET_RIGHT };
                let c = rect.center().y;
                ui.painter().text(pos2(rect.left() + 8.0, c), egui::Align2::CENTER_CENTER, glyph, prop(11.0), if resp.hovered() { p.text } else { p.faint });
                ui.painter().text(pos2(rect.left() + 21.0, c), egui::Align2::CENTER_CENTER, crate::chrome::icon::FOLDER, prop(12.0), p.faint);
                let shown = ui.painter().text(pos2(rect.left() + 30.0, c), egui::Align2::LEFT_CENTER, label, prop(12.5), p.dim);
                ui.painter().text(pos2(shown.right() + 6.0, c), egui::Align2::LEFT_CENTER, count.to_string(), prop(11.0), p.faint);
                let side = side_key(ui, &resp);
                if resp.on_hover_text(if *open { "Hide the branches in this folder" } else { "Show the branches in this folder" }).clicked() || side == Some(!*open) {
                    if !self.closed_folders.remove(path) {
                        self.closed_folders.insert(path.clone());
                    }
                    self.expanded_gen += 1;
                }
            }
        });
    }

    fn branch_row(&mut self, ui: &mut Ui, cx: &mut Cx, b: &Branch, label: &str) {
        let p = cx.pal.clone();
        let picked = !b.is_remote && self.picked.contains(&b.name);
        let key = row_key(("branch", b.is_remote, &b.name));
        let (rect, resp) = keyed_row(ui, ROW, picked || self.clicked == Some(key), &p, ("sidebar branch", b.is_remote, &b.name));
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, picked, label));
        // Coloured as its lane is in the graph, where it's there to be.
        let lane = cx.data.lane_of(&b.name);
        let text_color = match lane {
            Some(l) => p.series_text(l as usize),
            None if b.is_current => p.text,
            None => p.dim,
        };
        // Any branch opens to its commits. Ones with something incoming start open.
        let open = self.is_open(b);
        {
            let hit = egui::Rect::from_min_size(rect.min, vec2(24.0, ROW));
            // For the mouse. Right and Left do this from the keyboard, and it mustn't be a stop
            // of its own, or Down would land on the next row's caret and not its row.
            let caret = ui.interact(hit, resp.id.with("expand"), Sense::CLICK);
            let name = format!("{} {}", if open { "Collapse" } else { "Expand" }, b.name);
            caret.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
            let glyph = if open { crate::chrome::icon::CARET_DOWN } else { crate::chrome::icon::CARET_RIGHT };
            ui.painter().text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::CENTER_CENTER, glyph, prop(11.0), if caret.hovered() { p.text } else { p.faint });
            let side = side_key(ui, &resp);
            if caret.clicked() || side == Some(!open) {
                self.expanded.insert(b.name.clone(), !open);
                self.expanded_gen += 1;
            }
        }
        if picked {
            ui.painter().text(pos2(rect.left() + 21.0, rect.center().y), egui::Align2::CENTER_CENTER, crate::chrome::icon::CHECK, prop(12.0), p.accent);
        } else if b.is_current {
            // The current branch has a mark where the others have a dot. The row's background is
            // for what was clicked.
            let color = lane.map_or(p.accent, |l| p.series_text(l as usize));
            ui.painter().text(pos2(rect.left() + 21.0, rect.center().y), egui::Align2::CENTER_CENTER, crate::chrome::icon::CHECK_CIRCLE, prop(13.5), color);
        } else {
            let (fill, ring) = match lane {
                Some(l) => (p.lane(l), egui::Stroke::NONE),
                None => (p.panel, egui::Stroke::new(1.0, p.faint)),
            };
            ui.painter().circle(pos2(rect.left() + 21.0, rect.center().y), 3.5, fill, ring);
        }
        let mut right = rect.right() - 4.0;
        // Incoming comes last, at the edge, so it's the easiest to spot.
        if b.behind > 0 {
            right = count_pill(ui, right, rect.center().y, &format!("\u{E03E}{}", b.behind), p.incoming());
        }
        if b.ahead > 0 {
            right = count_pill(ui, right, rect.center().y, &format!("\u{E08E}{}", b.ahead), p.outgoing());
        }
        // Against the branch picked to compare with, quieter than the upstream's pills.
        let versus = if b.is_remote { None } else { self.compare_counts.get().and_then(|c| c.get(&b.name).copied()).filter(|&(a, z)| a > 0 || z > 0) };
        if let Some((ahead, behind)) = versus {
            let mut t = String::new();
            if ahead > 0 {
                t.push_str(&format!("{}{ahead}", crate::chrome::icon::ARROW_UP));
            }
            if behind > 0 {
                if !t.is_empty() {
                    t.push(' ');
                }
                t.push_str(&format!("{}{behind}", crate::chrome::icon::ARROW_DOWN));
            }
            let g = ui.painter().layout_no_wrap(t, prop(10.5), p.dim);
            right -= g.size().x;
            ui.painter().galley(pos2(right, rect.center().y - g.size().y / 2.0), g, p.dim);
            right -= 6.0;
        }
        if b.upstream_gone {
            let g = ui.painter().layout_no_wrap("gone".to_string(), prop(10.5), p.warn);
            right -= g.size().x;
            ui.painter().galley(pos2(right, rect.center().y - g.size().y / 2.0), g, p.warn);
            right -= 4.0;
        }
        if b.worktree.is_some() && !b.is_current {
            let g = ui.painter().layout_no_wrap("wt".to_string(), prop(10.5), p.series_text(6));
            right -= g.size().x;
            ui.painter().galley(pos2(right, rect.center().y - g.size().y / 2.0), g, p.series_text(6));
            right -= 4.0;
        }
        paint_text(ui, egui::Rect::from_min_max(pos2(rect.left() + 30.0, rect.top()), pos2(right, rect.bottom())), label, prop(12.5), text_color);
        let against = versus.zip(self.compare.as_ref()).map(|((ahead, behind), c)| format!("\n{}", ahead_behind_words(ahead, behind, &c.0))).unwrap_or_default();
        let resp = resp.on_hover_text(format!("{}{}\n{}\n{} · {}{against}", b.name, if b.is_current { " (current branch)" } else { "" }, b.subject, b.author, gitem_core::util::relative_time(b.date, gitem_core::util::now_ts())));
        let picking = !b.is_remote && ui.input(|i| i.modifiers.command);
        if resp.clicked() && picking {
            // Those that can't be deleted can't be picked, and say so only by not changing.
            if can_pick(b) && !self.picked.remove(&b.name) {
                self.picked.insert(b.name.clone());
            }
        } else if resp.clicked() {
            self.clicked = Some(key);
            cx.inspect(&b.sha);
        }
        if resp.double_clicked() && !b.is_current && !picking {
            if b.is_remote {
                cx.run(cx.data.check_out_remote(&b.name));
            } else {
                cx.run(ops::checkout(&b.name));
            }
        }
        resp.context_menu(|ui| menus::branch_menu(ui, cx, b));
        if open {
            self.branch_details(ui, cx, b);
        }
    }

    /// What's on the upstream but not here, what's here but not on the upstream, and
    /// the branch's latest commits.
    fn branch_details(&mut self, ui: &mut Ui, cx: &mut Cx, b: &Branch) {
        let p = cx.pal.clone();
        let upstream = b.upstream.clone().filter(|_| !b.is_remote && !b.upstream_gone);
        let (clicked, under) = (&mut self.clicked, ("branch", b.is_remote, &b.name));
        let t = self.tracking.entry(b.name.clone()).or_default();
        if t.refs_gen != Some(cx.data.refs_gen) {
            t.refs_gen = Some(cx.data.refs_gen);
            let r = cx.repo.clone();
            // The short name would mean a tag of the same name, if there is one.
            let (rev, limit) = (b.rev_among(cx.data.tags()), t.commits_limit);
            let own = rev.clone();
            t.commits.spawn(ui.ctx(), move || r.log(&LogQuery { revs: vec![own], limit, ..Default::default() }));
            if let Some(up) = &upstream {
                for (task, count, limit, range) in [(&mut t.incoming, b.behind, t.incoming_limit, format!("{rev}..{up}")), (&mut t.outgoing, b.ahead, t.outgoing_limit, format!("{up}..{rev}"))] {
                    if count > 0 {
                        let r = cx.repo.clone();
                        task.spawn(ui.ctx(), move || r.log(&LogQuery { revs: vec![range], limit, ..Default::default() }));
                    } else {
                        task.value = None;
                    }
                }
            }
        }
        let mut headed = false;
        if let Some(up) = &upstream {
            if b.behind > 0 {
                headed = true;
                if tracking_heading(ui, crate::chrome::icon::ARROW_DOWN, &format!("Incoming from {up}"), b.behind, p.incoming(), b.is_current.then_some("Pull")) {
                    cx.run(ops::pull(crate::app::pull_mode(&cx.settings.pull_mode), cx.settings.pull_autostash));
                }
                if listed_commits(ui, cx, clicked, row_key((under, "incoming")), t.incoming.get(), Some(b.behind as usize), t.incoming_limit, TRACKING_PAGE, t.incoming.busy()) {
                    t.incoming_limit += TRACKING_PAGE;
                    t.refs_gen = None;
                }
            }
            if b.ahead > 0 {
                headed = true;
                if tracking_heading(ui, crate::chrome::icon::ARROW_UP, &format!("Outgoing to {up}"), b.ahead, p.outgoing(), b.is_current.then_some("Push")) {
                    let names: Vec<&str> = cx.data.remotes().iter().map(|x| x.name.as_str()).collect();
                    let op = ops::push_to_upstream(Some(&b.name), Some(up), &names);
                    cx.run(op);
                }
                if listed_commits(ui, cx, clicked, row_key((under, "outgoing")), t.outgoing.get(), Some(b.ahead as usize), t.outgoing_limit, TRACKING_PAGE, t.outgoing.busy()) {
                    t.outgoing_limit += TRACKING_PAGE;
                    t.refs_gen = None;
                }
            }
        }
        // A heading only when there's something else to tell these apart from.
        if headed {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            ui.painter().text(pos2(rect.left() + 21.0, rect.center().y), egui::Align2::CENTER_CENTER, crate::chrome::icon::GIT_COMMIT, prop(12.0), p.dim);
            paint_text(ui, egui::Rect::from_min_max(pos2(rect.left() + 30.0, rect.top()), rect.max), "Latest commits", prop(11.5), p.dim);
        }
        if listed_commits(ui, cx, clicked, row_key((under, "latest")), t.commits.get(), None, t.commits_limit, BRANCH_PAGE, t.commits.busy()) {
            t.commits_limit += BRANCH_PAGE;
            t.refs_gen = None;
        }
    }

    fn remotes(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let Some(lists) = self.lists.take() else { return };
        let refs = lists.refs.clone();
        let action = section(ui, "sb-remotes", crate::chrome::icon::CLOUD, p.series[6], "Remotes", &refs.remotes.len().to_string(), false, &[(crate::chrome::icon::PLUS, "Add remote")], &p, |ui| {
            for (n, r) in refs.remotes.iter().enumerate() {
                let header = egui::CollapsingHeader::new(RichText::new(&r.name).size(12.5)).id_salt(("remote", &r.name)).show(ui, |ui| {
                    if let Some((lines, open)) = lists.remotes.get(n) {
                        self.branch_lines(ui, cx, &refs, lines, open);
                    }
                });
                header.header_response.on_hover_text(gitem_core::util::mask_url_credentials(&r.fetch_url)).context_menu(|ui| {
                    if ui.button("Fetch").clicked() {
                        cx.run(ops::fetch(&ops::FetchOpts { remote: Some(r.name.clone()), prune: cx.settings.prune_on_fetch, ..Default::default() }));
                        ui.close();
                    }
                    if ui.button("Prune").clicked() {
                        cx.run(ops::remote_prune(&r.name));
                        ui.close();
                    }
                    if ui.button("Edit…").clicked() {
                        cx.form(forms::edit_remote(r.name.clone(), r.fetch_url.clone()));
                        ui.close();
                    }
                    if ui.button("Copy URL").clicked() {
                        cx.copy(r.fetch_url.clone());
                        if gitem_core::util::mask_url_credentials(&r.fetch_url) != r.fetch_url {
                            cx.warn("Copied, with the password or token in this URL.");
                        }
                        ui.close();
                    }
                    if let Some(f) = gitem_core::forge::identify(&r.fetch_url, &cx.settings.custom_hosts)
                        && ui.button("Open in browser").clicked() {
                            cx.url(f.web_url());
                            ui.close();
                        }
                    if ui.button("Remove…").clicked() {
                        cx.confirm("Remove remote", &format!("Remove the remote {}? Its remote-tracking branches go too.", r.name), "Remove", ops::remote_remove(&r.name));
                        ui.close();
                    }
                });
            }
        });
        self.lists = Some(lists);
        if action.is_some() {
            cx.form(forms::add_remote());
        }
    }

    fn tags(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let Some(lists) = self.lists.as_ref() else { return };
        let (refs, list) = (&lists.refs, &lists.tags);
        let action = section(ui, "sb-tags", crate::chrome::icon::TAG, p.series[3], "Tags", &list.len().to_string(), false, &[(crate::chrome::icon::PLUS, "New tag")], &p, |ui| {
            visible_rows(ui, ROW, list.len(), |ui, range| {
                for i in &list[range] {
                    let t = &refs.tags[*i];
                    let key = row_key(("tag", &t.name));
                    let (rect, resp) = keyed_row(ui, ROW, self.clicked == Some(key), &p, ("sidebar tag", &t.name));
                    paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(8.0, 0.0), rect.max), &format!("◆ {}", t.name), prop(12.5), p.dim);
                    // Painted, so this is how a screen reader or a test gets its name.
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, t.name.as_str()));
                    let resp = if t.subject.is_empty() { resp } else { resp.on_hover_text(&t.subject) };
                    if resp.clicked() {
                        self.clicked = Some(key);
                        cx.inspect(&t.sha);
                    }
                    resp.context_menu(|ui| menus::tag_menu(ui, cx, t));
                }
            });
        });
        if action.is_some() {
            cx.form(forms::new_tag(None));
        }
    }

    fn stashes(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let list = cx.data.stashes().to_vec();
        let mut actions = vec![(crate::chrome::icon::PLUS, "New stash")];
        if !list.is_empty() {
            actions.push((crate::chrome::icon::TRASH, "Clear all stashes"));
        }
        let action = section(ui, "sb-stashes", crate::chrome::icon::ARCHIVE, p.series[4], "Stashes", &list.len().to_string(), false, &actions, &p, |ui| {
            for s in &list {
                let key = row_key(("stash", &s.sha));
                let (rect, resp) = row(ui, ROW, self.clicked == Some(key), &p);
                paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(8.0, 0.0), rect.max), &s.message, prop(12.5), p.dim);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s.message.as_str()));
                let resp = resp.on_hover_text(format!("{} on {}", s.selector, s.branch));
                if resp.clicked() {
                    self.clicked = Some(key);
                    cx.inspect(&s.sha);
                }
                resp.context_menu(|ui| menus::stash_menu(ui, cx, s));
            }
        });
        match action {
            Some(0) => cx.form(forms::stash_form(Vec::new())),
            Some(_) => cx.confirm("Clear stashes", &format!("Permanently delete all {} stashes?", list.len()), "Clear all", ops::stash_clear()),
            None => {}
        }
    }

    fn worktrees(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let list = cx.data.worktrees().to_vec();
        let action = section(ui, "sb-worktrees", crate::chrome::icon::TREE_STRUCTURE, p.series[2], "Worktrees", &list.len().to_string(), false, &[(crate::chrome::icon::PLUS, "Add worktree")], &p, |ui| {
            for w in &list {
                let key = row_key(("worktree", &w.path));
                let (rect, resp) = row(ui, ROW, self.clicked == Some(key), &p);
                let name = w.branch.clone().unwrap_or_else(|| "detached".to_string());
                // The one that's open here is marked as the current branch is.
                let mut right = rect.right();
                if w.is_current {
                    right -= 20.0;
                    ui.painter().text(pos2(rect.right() - 11.0, rect.center().y), egui::Align2::CENTER_CENTER, crate::chrome::icon::CHECK_CIRCLE, prop(13.5), p.accent);
                }
                paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(8.0, 0.0), pos2(right, rect.bottom())), &name, prop(12.5), if w.is_current { p.text } else { p.dim });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.as_str()));
                let resp = resp.on_hover_text(if w.is_current { format!("{}\nOpen here", w.path) } else { w.path.clone() });
                if resp.clicked() {
                    self.clicked = Some(key);
                }
                if resp.double_clicked() && !w.is_current {
                    cx.out.push(crate::action::Action::OpenRepo(w.path.clone().into()));
                }
                resp.context_menu(|ui| menus::worktree_menu(ui, cx, w));
            }
        });
        if action.is_some() {
            cx.form(forms::add_worktree(cx.repo, cx.data.ref_names(), None));
        }
    }

    fn contributor_list(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        section(ui, "sb-contrib", crate::chrome::icon::USERS_THREE, p.series[2], "Contributors", "", false, &[], &p, |ui| {
            if self.contributors_gen != Some(cx.data.refs_gen) && !self.contributors.busy() {
                self.contributors_gen = Some(cx.data.refs_gen);
                self.contributors.spawn_git(ui.ctx(), cx.repo, |r| r.people("HEAD"));
            }
            if let Some(list) = self.contributors.value.take() {
                let matching: Vec<&Contributor> = list.iter().filter(|c| self.matches(&c.name)).collect();
                for c in matching.iter().take(self.contributors_shown) {
                    let key = row_key(("contributor", &c.email));
                    let (rect, resp) = row(ui, ROW, self.clicked == Some(key), &p);
                    paint_avatar(ui, pos2(rect.left() + 12.0, rect.center().y), 7.0, &c.name, &c.email, &p, cx.settings.gravatar);
                    paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(24.0, 0.0), egui::pos2(rect.right() - 40.0, rect.bottom())), &c.name, prop(12.5), p.dim);
                    paint_text(ui, egui::Rect::from_min_max(egui::pos2(rect.right() - 36.0, rect.top()), rect.max), &c.commits.to_string(), mono(11.0), p.faint);
                    if resp.on_hover_text(&c.email).clicked() {
                        self.clicked = Some(key);
                        cx.open(Tab::search(&format!("@:{}", c.email)));
                    }
                }
                let left = matching.len().saturating_sub(self.contributors_shown);
                if left > 0 && load_more_row(ui, CONTRIBUTORS_PAGE, Some(left), false) {
                    self.contributors_shown += CONTRIBUTORS_PAGE;
                }
                self.contributors.value = Some(list);
            }
        });
    }

    fn submodules(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        let list = cx.data.submodules().to_vec();
        if list.is_empty() {
            return;
        }
        section(ui, "sb-subs", crate::chrome::icon::PACKAGE, p.series[1], "Submodules", &list.len().to_string(), false, &[], &p, |ui| {
            for s in &list {
                let key = row_key(("submodule", &s.path));
                let (rect, resp) = row(ui, ROW, self.clicked == Some(key), &p);
                paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(8.0, 0.0), rect.max), &s.path, prop(12.5), p.dim);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s.path.as_str()));
                if resp.on_hover_text(&s.url).clicked() {
                    self.clicked = Some(key);
                    cx.open(Tab::Tools(Box::default()));
                }
            }
        });
    }
}

/// The compared branch as the settings keep it: its full ref, so a local `x` and a remote
/// branch called `x` stay apart.
fn compare_to_ref(c: &(String, bool)) -> String {
    format!("{}{}", if c.1 { "refs/remotes/" } else { "refs/heads/" }, c.0)
}

fn compare_from_ref(r: &str) -> Option<(String, bool)> {
    let (name, remote) = match r.strip_prefix("refs/heads/") {
        Some(n) => (n, false),
        None => (r.strip_prefix("refs/remotes/")?, true),
    };
    (!name.is_empty()).then(|| (name.to_string(), remote))
}

/// "3 commits ahead of main, 1 behind", for a branch counted against another.
fn ahead_behind_words(ahead: u32, behind: u32, other: &str) -> String {
    let commits = |n: u32| if n == 1 { "1 commit".to_string() } else { format!("{n} commits") };
    match (ahead, behind) {
        (0, z) => format!("{} behind {other}", commits(z)),
        (a, 0) => format!("{} ahead of {other}", commits(a)),
        (a, z) => format!("{} ahead of {other}, {z} behind", commits(a)),
    }
}

/// A small coloured count, right-aligned at `right`. Returns the space left of it.
fn count_pill(ui: &Ui, right: f32, y: f32, text: &str, color: egui::Color32) -> f32 {
    let g = ui.painter().layout_no_wrap(text.to_string(), mono(10.5), egui::Color32::WHITE);
    let size = vec2(g.size().x + 8.0, 15.0);
    let r = egui::Rect::from_min_size(pos2(right - size.x, y - size.y / 2.0), size);
    ui.painter().rect_filled(r, 7.0, color);
    ui.painter().galley(pos2(r.left() + 4.0, y - g.size().y / 2.0), g, egui::Color32::WHITE);
    r.left() - 3.0
}

/// Returns whether the action button was clicked.
fn tracking_heading(ui: &mut Ui, glyph: &str, title: &str, count: u32, color: egui::Color32, action: Option<&str>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    ui.painter().text(pos2(rect.left() + 21.0, rect.center().y), egui::Align2::CENTER_CENTER, glyph, prop(12.0), color);
    let mut right = rect.right() - 4.0;
    let mut clicked = false;
    if let Some(label) = action {
        let btn = egui::Rect::from_min_size(pos2(right - 42.0, rect.top() + 2.0), vec2(42.0, ROW - 4.0));
        clicked = ui.put(btn, egui::Button::new(RichText::new(label).size(11.0))).clicked();
        right = btn.left() - 4.0;
    }
    let text = format!("{title} ({count})");
    let label = ui.interact(egui::Rect::from_min_max(pos2(rect.left() + 30.0, rect.top()), pos2(right, rect.bottom())), ui.id().with(("tracking", title)), Sense::hover());
    label.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
    paint_text(ui, label.rect, &text, prop(11.5), color);
    label.on_hover_text(text.as_str());
    clicked
}

/// Commits under a branch. `total` is how many exist, when that's known; otherwise there
/// may be more whenever the list reached `limit`. `list_key` tells this list's rows from the
/// same commits listed elsewhere. Returns whether more were asked for.
#[allow(clippy::too_many_arguments)]
fn listed_commits(ui: &mut Ui, cx: &mut Cx, clicked: &mut Option<egui::Id>, list_key: egui::Id, commits: Option<&Vec<Commit>>, total: Option<usize>, limit: usize, step: usize, busy: bool) -> bool {
    let p = cx.pal.clone();
    let Some(list) = commits else {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        paint_text(ui, egui::Rect::from_min_max(pos2(rect.left() + 30.0, rect.top()), rect.max), "Loading…", prop(12.0), p.faint);
        return false;
    };
    for c in list {
        let key = list_key.with(&c.sha);
        let (rect, resp) = row(ui, ROW, *clicked == Some(key), &p);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, c.subject.as_str()));
        paint_avatar(ui, pos2(rect.left() + 37.0, rect.center().y), 7.0, &c.author_name, &c.author_email, &p, cx.settings.gravatar);
        paint_text(ui, egui::Rect::from_min_max(rect.min + vec2(49.0, 0.0), rect.max), &c.subject, prop(12.5), p.text);
        let resp = resp.on_hover_ui(|ui| commit_card(ui, &c.sha, &c.author_name, &c.author_email, c.author_time, &c.subject, &p, cx.settings.gravatar));
        if resp.clicked() {
            *clicked = Some(key);
            cx.inspect(&c.sha);
        }
        resp.context_menu(|ui| menus::commit_menu(ui, cx, c));
    }
    let left = total.map(|t| t.saturating_sub(list.len()));
    let more = left.map_or(list.len() >= limit, |l| l > 0);
    more && load_more_row(ui, step, left, busy)
}

/// A collapsible section: a tall header that lights up on hover, with icon buttons on
/// its right, which work with the section open or closed. `detail` follows the title
/// in a fainter colour. Returns which action was clicked.
#[allow(clippy::too_many_arguments)]
fn section(ui: &mut Ui, salt: &str, glyph: &str, tint: egui::Color32, title: &str, detail: &str, default_open: bool, actions: &[(&str, &str)], p: &crate::theme::Palette, body: impl FnOnce(&mut Ui)) -> Option<usize> {
    let id = ui.id().with(salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), SECTION_ROW), Sense::click());
    let name = format!("{title} section");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    let lit = ui.rect_contains_pointer(rect);
    if lit {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, p.hover);
    }
    let y = rect.center().y;
    let caret = if state.is_open() { crate::chrome::icon::CARET_DOWN } else { crate::chrome::icon::CARET_RIGHT };
    ui.painter().text(pos2(rect.left() + 9.0, y), egui::Align2::CENTER_CENTER, caret, prop(11.0), if lit { p.text } else { p.faint });
    ui.painter().text(pos2(rect.left() + 25.0, y), egui::Align2::CENTER_CENTER, glyph, prop(15.0), tint);

    const ACTION: f32 = 24.0;
    let mut clicked = None;
    let mut right = rect.right() - 2.0;
    for (i, (icon, label)) in actions.iter().enumerate().rev() {
        let r = egui::Rect::from_min_size(pos2(right - ACTION, y - 11.0), vec2(ACTION, 22.0));
        let a = ui.interact(r, id.with(("action", i)), Sense::click());
        a.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, *label));
        if a.hovered() {
            ui.painter().rect_filled(r, 4.0, p.button_hover);
        }
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *icon, prop(15.0), if a.hovered() { p.text } else if lit { p.dim } else { p.faint });
        if a.on_hover_text(*label).clicked() {
            clicked = Some(i);
        }
        right = r.left();
    }

    let text = egui::Rect::from_min_max(pos2(rect.left() + 38.0, rect.top()), pos2(right - 2.0, rect.bottom()));
    let painter = ui.painter().with_clip_rect(text.intersect(ui.clip_rect()));
    let shown = painter.text(pos2(text.left(), y), egui::Align2::LEFT_CENTER, title, prop(12.5), if lit { p.text } else { p.dim });
    if !detail.is_empty() {
        painter.text(pos2(shown.right() + 7.0, y), egui::Align2::LEFT_CENTER, detail, prop(11.5), p.faint);
    }
    if resp.clicked() {
        state.toggle(ui);
    }
    state.show_body_unindented(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 0, top: 0, bottom: 2 }).show(ui, body);
    });
    clicked
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    #[test]
    fn the_compared_branch_keeps_whether_its_remote() {
        for c in [("main".to_string(), false), ("origin/main".to_string(), true), ("team/x".to_string(), false)] {
            assert_eq!(compare_from_ref(&compare_to_ref(&c)), Some(c.clone()));
        }
        assert_eq!(compare_from_ref("refs/tags/v1"), None);
        assert_eq!(compare_from_ref("refs/heads/"), None);
    }

    #[test]
    fn counts_against_another_branch_in_words() {
        assert_eq!(ahead_behind_words(3, 1, "main"), "3 commits ahead of main, 1 behind");
        assert_eq!(ahead_behind_words(1, 0, "main"), "1 commit ahead of main");
        assert_eq!(ahead_behind_words(0, 2, "origin/dev"), "2 commits behind origin/dev");
    }

    fn labels(lines: &[BranchLine]) -> Vec<String> {
        lines
            .iter()
            .map(|l| match l {
                BranchLine::Folder { label, depth, count, open, .. } => format!("{}{}{label}/ {count}", "  ".repeat(*depth), if *open { "" } else { "+" }),
                BranchLine::Branch { label, depth, .. } => format!("{}{label}", "  ".repeat(*depth)),
            })
            .collect()
    }

    #[test]
    fn slashes_make_folders_of_two_or_more_in_the_order_they_come() {
        let names = [(0, "main"), (1, "team/alpha/one"), (2, "fix/typo"), (3, "team/alpha/two"), (4, "team/beta/three"), (5, "topic")];
        let lines = branch_tree(&names, &HashSet::new(), false);
        assert_eq!(labels(&lines), ["main", "team/ 3", "  alpha/ 2", "    one", "    two", "  beta/three", "fix/typo", "topic"]);
        let closed: HashSet<String> = ["team/alpha".to_string()].into();
        assert_eq!(labels(&branch_tree(&names, &closed, false)), ["main", "team/ 3", "  +alpha/ 2", "  beta/three", "fix/typo", "topic"]);
        assert_eq!(labels(&branch_tree(&names, &closed, true))[3], "    one", "a filter looks inside");
        let top: HashSet<String> = ["team".to_string()].into();
        assert_eq!(labels(&branch_tree(&names, &top, false)), ["main", "+team/ 3", "fix/typo", "topic"]);
    }

    /// A remote's branches fold the same way, and its folders close apart from a local one of
    /// the same name.
    #[test]
    fn a_remotes_branches_make_folders_of_their_own() {
        let names = [(0, "main"), (1, "ulas/branch-a"), (2, "ulas/branch-b")];
        assert_eq!(labels(&remote_tree("origin", &names, &HashSet::new(), false)), ["main", "ulas/ 2", "  branch-a", "  branch-b"]);
        let local_closed: HashSet<String> = ["ulas".to_string()].into();
        assert_eq!(labels(&remote_tree("origin", &names, &local_closed, false))[1], "ulas/ 2", "closing the local folder leaves this one");
        let closed: HashSet<String> = [":origin/ulas".to_string()].into();
        assert_eq!(labels(&remote_tree("origin", &names, &closed, false)), ["main", "+ulas/ 2"]);
        assert_eq!(labels(&branch_tree(&names, &closed, false))[1], "ulas/ 2", "and the other way round");
    }

    /// A branch can't be both `a` and `a/b`, but a name can end up looking odd, and must still show.
    #[test]
    fn nothing_is_lost_from_the_list() {
        let names = [(0, "a/"), (1, "a//b"), (2, "/c"), (3, "/d")];
        let shown = labels(&branch_tree(&names, &HashSet::new(), false)).join(" ");
        assert!(shown.contains('b') && shown.contains('c') && shown.contains('d'), "{shown}");
    }
}
