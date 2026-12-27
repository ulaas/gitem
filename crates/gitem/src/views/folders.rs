//! Folders: every repository in a folder on one page, whether it's open in gitem or not. The
//! folder needn't be a repository. Each row says where its repository stands, and fetches,
//! pulls or pushes it from there.
//!
//! What's run here doesn't go through a repository's queue, as most of these have none. Failures
//! are said in the row and not in the error dialog, whose fixes act on the repository showing.
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align, Color32, Layout, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use gitem_core::ops::{self, GitOp};
use gitem_core::overview::Overview;
use gitem_core::{GitExe, Repo};

use crate::action::{Action, Cx};
use crate::chrome::icon;
use crate::forms::{self, FormDialog};
use crate::task::Task;
use crate::theme::Palette;
use crate::widgets::*;

/// How far down a folder is searched.
const DEPTH: usize = 4;
const READS_AT_ONCE: usize = 6;
/// Fewer than reads: these all reach for the network, often for the same host.
const WRITES_AT_ONCE: usize = 4;
/// Coming back to the page reads everything again, but not if that was only just done.
const FRESH_FOR: Duration = Duration::from_secs(10);
const ROW: f32 = 46.0;
const ACTIONS_W: f32 = 286.0;
/// Without their words, only an icon and a count.
const ACTIONS_COMPACT_W: f32 = 176.0;
/// Narrower than this, the row's buttons go without their words.
const COMPACT: f32 = 1020.0;
/// Narrower than this and the table scrolls sideways, so no column has to go.
const MIN_W: f32 = 760.0;
const NOT_ALLOWED: &str = "Its config names programs that you haven't said can run. Open it to decide.";

enum Msg<R> {
    Started(String),
    Done(String, R),
}

type Job<R> = (String, Box<dyn FnOnce() -> R + Send>);

/// Jobs for many repositories, a few at a time. Each has the repository's path as its key.
struct Pool<R> {
    queue: Arc<Mutex<VecDeque<Job<R>>>>,
    tx: Sender<Msg<R>>,
    rx: Receiver<Msg<R>>,
    workers: Vec<Task<()>>,
    at_once: usize,
}

impl<R: Send + 'static> Pool<R> {
    fn new(at_once: usize) -> Self {
        let (tx, rx) = channel();
        Self { queue: Default::default(), tx, rx, workers: Vec::new(), at_once }
    }

    fn add(&self, key: &str, f: impl FnOnce() -> R + Send + 'static) {
        self.queue.lock().unwrap().push_back((key.to_string(), Box::new(f)));
    }

    /// What has happened since the last frame. Also starts what there's room for.
    fn tick(&mut self, ctx: &egui::Context) -> Vec<Msg<R>> {
        self.workers.retain_mut(|w| {
            w.poll();
            w.busy()
        });
        let waiting = self.queue.lock().unwrap().len();
        for _ in 0..waiting.min(self.at_once.saturating_sub(self.workers.len())) {
            let (queue, tx, ctx2) = (self.queue.clone(), self.tx.clone(), ctx.clone());
            let mut t = Task::default();
            t.spawn(ctx, move || -> Result<(), String> {
                loop {
                    // Not in the `while let`, which would hold the lock while the job runs.
                    let next = queue.lock().unwrap().pop_front();
                    let Some((key, job)) = next else { return Ok(()) };
                    let _ = tx.send(Msg::Started(key.clone()));
                    ctx2.request_repaint();
                    let _ = tx.send(Msg::Done(key, job()));
                    ctx2.request_repaint();
                }
            });
            self.workers.push(t);
        }
        self.rx.try_iter().collect()
    }

    /// Drops what hasn't started, and says whose it was.
    fn clear(&self) -> Vec<String> {
        self.queue.lock().unwrap().drain(..).map(|(k, _)| k).collect()
    }
}

struct Row {
    path: String,
    /// From the folder down, such as `tools/alpha`.
    label: String,
    info: Option<Overview>,
    error: Option<String>,
    reading: bool,
    /// What's being done to it, such as "Fetching", and whether that has started.
    doing: Option<(&'static str, bool)>,
    /// How the last thing done to it from here went.
    outcome: Option<Result<String, String>>,
}

impl Row {
    fn needs_attention(&self) -> bool {
        self.error.is_some() || matches!(self.outcome, Some(Err(_))) || self.info.as_ref().is_some_and(|i| i.restricted || i.conflicts > 0 || i.in_operation() || i.upstream_gone || i.branch.is_none())
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Show {
    #[default]
    All,
    Changed,
    ToPush,
    ToPull,
    Attention,
}

impl Show {
    const EVERY: [(Show, &'static str); 5] = [(Show::All, "All"), (Show::Changed, "Changed"), (Show::ToPush, "To push"), (Show::ToPull, "To pull"), (Show::Attention, "Needs attention")];

    fn has(self, r: &Row) -> bool {
        let info = |f: fn(&Overview) -> bool| r.info.as_ref().is_some_and(f);
        match self {
            Show::All => true,
            Show::Changed => info(Overview::is_dirty),
            Show::ToPush => info(|i| i.ahead > 0),
            Show::ToPull => info(|i| i.behind > 0),
            Show::Attention => r.needs_attention(),
        }
    }
}

/// One of the buttons for all of them, under way.
struct Bulk {
    done: &'static str,
    left: HashSet<String>,
    total: usize,
    failed: usize,
    stopped: usize,
}

/// What a dialog came back with. It's answered frames later, away from this view.
enum Ask {
    Run(String, &'static str, Box<GitOp>),
    PushAll(Vec<String>),
}

/// What a row or its menu asked for, done once the rows are drawn.
enum Click {
    Run(usize, &'static str, Box<GitOp>),
    Publish(usize),
    NewBranch(usize),
    CheckOut(usize),
    Stash(usize),
    Read(usize),
}

pub struct FoldersView {
    /// The folder showing, or the first one if it's not on the list.
    selected: Option<String>,
    loaded: Option<String>,
    pick: Task<Option<PathBuf>>,
    scan: Task<Vec<PathBuf>>,
    scan_stop: Arc<AtomicBool>,
    rows: Vec<Row>,
    reads: Pool<Result<Overview, String>>,
    writes: Pool<Result<String, String>>,
    asks: (Sender<Ask>, Receiver<Ask>),
    bulk: Option<Bulk>,
    filter: String,
    show: Show,
    read_at: Option<Instant>,
    last_pass: u64,
    was_focused: bool,
    seen: (u64, u64),
}

impl Default for FoldersView {
    fn default() -> Self {
        Self {
            selected: None,
            loaded: None,
            pick: Default::default(),
            scan: Default::default(),
            scan_stop: Default::default(),
            rows: Vec::new(),
            reads: Pool::new(READS_AT_ONCE),
            writes: Pool::new(WRITES_AT_ONCE),
            asks: channel(),
            bulk: None,
            filter: String::new(),
            show: Show::All,
            read_at: None,
            last_pass: 0,
            was_focused: true,
            seen: (0, 0),
        }
    }
}

/// Closing the page stops the reading. What was asked for goes on: a pull isn't left halfway.
impl Drop for FoldersView {
    fn drop(&mut self) {
        self.scan_stop.store(true, Ordering::Relaxed);
        self.reads.clear();
    }
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn same_path(a: &str, b: &str) -> bool {
    let norm = |p: &str| {
        let p = shown_path(p);
        let p = p.trim_end_matches('/');
        if cfg!(windows) { p.to_lowercase() } else { p.to_string() }
    };
    norm(a) == norm(b)
}

/// The line of git's output that says what went wrong. The last one is often only a hint.
fn headline(error: &str) -> &str {
    let find = |f: &dyn Fn(&str) -> bool| error.lines().map(str::trim).find(|l| f(l));
    find(&|l| l.contains("[rejected]") || l.contains("[remote rejected]"))
        .or_else(|| find(&|l| l.starts_with("fatal:")))
        .or_else(|| find(&|l| l.starts_with("error:")))
        .or_else(|| error.lines().map(str::trim).rfind(|l| !l.is_empty()))
        .unwrap_or("It didn't work.")
}

fn read_one(git: GitExe, path: String) -> impl FnOnce() -> Result<Overview, String> + Send {
    move || Overview::read(git, Path::new(&path)).map_err(|e| e.to_string())
}

/// Opened again right before, so config that arrived since the page was read counts too.
fn run_one(git: GitExe, path: String, op: GitOp) -> impl FnOnce() -> Result<String, String> + Send {
    move || {
        let repo = Repo::open(git, Path::new(&path)).map_err(|e| e.to_string())?;
        if repo.trust.restricted() {
            return Err(NOT_ALLOWED.to_string());
        }
        op.run(&repo.git, Some(&repo.root), None, &mut |_| {}).map(|o| op.outcome_note(&o).unwrap_or_default()).map_err(|e| gitem_core::util::mask_url_credentials(&e.to_string()))
    }
}

fn push_op(i: &Overview) -> GitOp {
    let names: Vec<&str> = i.remotes.iter().map(|r| r.name.as_str()).collect();
    ops::push_to_upstream(i.branch.as_deref(), i.upstream.as_deref(), &names)
}

impl FoldersView {
    pub fn key(&self) -> String {
        "folders".into()
    }
    pub fn title(&self) -> String {
        "Folders".into()
    }

    fn read(&mut self, git: &GitExe, i: usize) {
        let r = &mut self.rows[i];
        if !r.reading {
            r.reading = true;
            self.reads.add(&r.path, read_one(git.clone(), r.path.clone()));
        }
    }

    fn read_all(&mut self, git: &GitExe) {
        self.read_at = Some(Instant::now());
        for i in 0..self.rows.len() {
            self.read(git, i);
        }
    }

    fn start(&mut self, cx: &Cx, i: usize, doing: &'static str, op: GitOp) -> bool {
        let r = &mut self.rows[i];
        if r.doing.is_some() {
            return false;
        }
        let op = if cx.settings.recurse_submodules { ops::recursing_submodules(op) } else { op };
        r.doing = Some((doing, false));
        r.outcome = None;
        self.writes.add(&r.path, run_one(cx.repo.git.clone(), r.path.clone(), op));
        true
    }

    /// The same for many. Nobody's asked to sign in for these: one that needs it fails and says so.
    fn start_bulk(&mut self, cx: &Cx, which: &[usize], (done, doing): (&'static str, &'static str), op: impl Fn(&Overview) -> GitOp) {
        let mut left = HashSet::new();
        for &i in which {
            let Some(op) = self.rows[i].info.as_ref().map(&op) else { continue };
            if self.start(cx, i, doing, op.unattended()) {
                left.insert(self.rows[i].path.clone());
            }
        }
        if !left.is_empty() {
            self.bulk = Some(Bulk { done, total: left.len(), left, failed: 0, stopped: 0 });
        }
    }

    fn scan(&mut self, ctx: &egui::Context, folder: &str) {
        self.scan_stop.store(true, Ordering::Relaxed);
        self.scan_stop = Default::default();
        let (dir, stop) = (PathBuf::from(folder), self.scan_stop.clone());
        self.scan.spawn(ctx, move || {
            if !dir.is_dir() {
                return Err(format!("{} isn't there any more, or can't be reached.", shown_path(&slashed(&dir))));
            }
            Ok(gitem_core::repo::find_repos_until(&dir, DEPTH, &stop))
        });
    }

    fn poll(&mut self, ui: &Ui, cx: &mut Cx, folder: &str) {
        let git = cx.repo.git.clone();
        if self.loaded.as_deref() != Some(folder) {
            self.loaded = Some(folder.to_string());
            self.reads.clear();
            // A repository being written to here still finishes, but its row goes.
            for path in self.writes.clear() {
                self.finished(cx, &path, None);
            }
            self.bulk = None;
            self.rows.clear();
            self.scan.value = None;
            self.scan.error = None;
            self.scan(ui.ctx(), folder);
        }
        if self.scan.poll()
            && let Some(found) = self.scan.value.take()
        {
            let mut old: Vec<Row> = std::mem::take(&mut self.rows);
            for f in found {
                let path = slashed(&f);
                let label = f.strip_prefix(folder).map(slashed).ok().filter(|l| !l.is_empty()).unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).to_string());
                self.rows.push(match old.iter().position(|r| r.path == path) {
                    Some(at) => old.swap_remove(at),
                    None => Row { path, label, info: None, error: None, reading: false, doing: None, outcome: None },
                });
            }
            self.read_all(&git);
        }
        for m in self.reads.tick(ui.ctx()) {
            if let Msg::Done(path, result) = m
                && let Some(r) = self.rows.iter_mut().find(|r| r.path == path)
            {
                r.reading = false;
                match result {
                    Ok(i) => (r.info, r.error) = (Some(i), None),
                    Err(e) => (r.info, r.error) = (None, Some(e)),
                }
            }
        }
        for m in self.writes.tick(ui.ctx()) {
            match m {
                Msg::Started(path) => {
                    if let Some(r) = self.rows.iter_mut().find(|r| r.path == path) {
                        r.doing = r.doing.map(|(d, _)| (d, true));
                    }
                }
                Msg::Done(path, result) => {
                    self.finished(cx, &path, Some(result));
                    if let Some(i) = self.rows.iter().position(|r| r.path == path) {
                        // A read from before this ended may be out of date already.
                        self.rows[i].reading = false;
                        self.read(&git, i);
                    }
                }
            }
        }
        while let Ok(a) = self.asks.1.try_recv() {
            match a {
                Ask::Run(path, doing, op) => {
                    if let Some(i) = self.rows.iter().position(|r| r.path == path) {
                        self.start(cx, i, doing, *op);
                    }
                }
                Ask::PushAll(paths) => {
                    let which: Vec<usize> = (0..self.rows.len()).filter(|&i| paths.contains(&self.rows[i].path)).collect();
                    self.start_bulk(cx, &which, ("Pushed", "Pushing"), push_op);
                }
            }
        }
        // What changed while this wasn't looked at: in a terminal, or in another tab.
        let pass = ui.ctx().cumulative_pass_nr();
        let hidden = pass > self.last_pass + 2;
        self.last_pass = pass;
        let focused = ui.input(|i| i.focused);
        let regained = focused && !std::mem::replace(&mut self.was_focused, focused);
        let seen = (cx.data.status_gen, cx.data.forge_gen);
        let before = std::mem::replace(&mut self.seen, seen);
        if before.1 != seen.1 || ((hidden || regained) && self.read_at.is_some_and(|t| t.elapsed() > FRESH_FOR)) {
            self.read_all(&git);
        } else if before.0 != seen.0
            && let Some(i) = self.rows.iter().position(|r| same_path(&r.path, &cx.repo.root.to_string_lossy()))
        {
            self.read(&git, i);
        }
    }

    /// `None` for one that was stopped before it started.
    fn finished(&mut self, cx: &mut Cx, path: &str, result: Option<Result<String, String>>) {
        if let Some(b) = &mut self.bulk
            && b.left.remove(path)
        {
            b.stopped += usize::from(result.is_none());
            b.failed += usize::from(matches!(result, Some(Err(_))));
            if b.left.is_empty() {
                let mut text = format!("{} {}", b.done, plural(b.total - b.failed - b.stopped, "repository", "repositories"));
                if b.stopped > 0 {
                    text.push_str(&format!(", {} not started", b.stopped));
                }
                if b.failed > 0 {
                    cx.warn(format!("{text}. {} didn't work: see Needs attention.", b.failed));
                } else {
                    cx.done(text);
                }
                self.bulk = None;
            }
        }
        if let Some(r) = self.rows.iter_mut().find(|r| r.path == path) {
            r.doing = None;
            r.outcome = result;
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let p = cx.pal.clone();
        if self.pick.poll()
            && let Some(Some(dir)) = self.pick.value.take()
        {
            let dir = slashed(&dir);
            let known = cx.settings.repo_folders.iter().find(|f| same_path(f, &dir)).cloned();
            self.selected = Some(known.clone().unwrap_or_else(|| dir.clone()));
            if known.is_none() {
                cx.out.push(Action::Settings(Box::new(move |s| s.repo_folders.push(dir))));
                // It's on the list from the next frame.
                ui.ctx().request_repaint();
                return;
            }
        }
        let folders = cx.settings.repo_folders.clone();
        if folders.is_empty() {
            empty_state(ui, "No folders yet", "Add a folder that holds repositories to see them all here. It needn't be a repository itself.", &p);
            ui.add_space(12.0);
            ui.vertical_centered(|ui| self.add_folder(ui));
            return;
        }
        let folder = self.selected.clone().filter(|s| folders.contains(s)).unwrap_or_else(|| folders[0].clone());
        self.poll(ui, cx, &folder);
        self.folder_bar(ui, cx, &folders, &folder);
        if let Some(e) = &self.scan.error {
            error_box(ui, e, &p);
            return;
        }
        if self.rows.is_empty() {
            if self.scan.busy() {
                spinner_row(ui, "Looking for repositories…", &p);
            } else {
                empty_state(ui, "No repositories in this folder", &format!("Folders up to {DEPTH} levels down were searched."), &p);
            }
            return;
        }
        let shown = self.tool_bar(ui, cx, &p);
        ui.add_space(4.0);
        if shown.is_empty() {
            ui.label(RichText::new("No repositories match this filter.").color(p.dim));
            return;
        }
        let mut clicks = Vec::new();
        egui::ScrollArea::both().id_salt("folders").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width().max(MIN_W));
            ui.spacing_mut().item_spacing.y = 2.0;
            headings(ui, &p);
            for i in shown {
                self.row(ui, cx, i, &p, &mut clicks);
            }
        });
        for c in clicks {
            self.clicked(cx, c);
        }
    }

    fn add_folder(&mut self, ui: &mut Ui) {
        if ui.add_enabled(!self.pick.busy(), egui::Button::new("Add folder…")).on_disabled_hover_text("The folder picker is already open.").on_hover_text("Choose a folder that holds repositories").clicked() {
            pick(&mut self.pick, ui.ctx(), rfd::FileDialog::new(), true);
        }
    }

    fn folder_bar(&mut self, ui: &mut Ui, cx: &mut Cx, folders: &[String], folder: &str) {
        ui.horizontal_wrapped(|ui| {
            for f in folders {
                let shown = shown_path(f);
                let name = shown.trim_end_matches('/').rsplit('/').next().unwrap_or(&shown);
                let tab = ui.selectable_label(f == folder, format!("{}  {name}", icon::FOLDER_OPEN)).on_hover_text(&shown);
                accessible_name(&tab, name);
                if tab.clicked() {
                    self.selected = Some(f.clone());
                }
                tab.context_menu(|ui| {
                    if ui.button("Copy path").clicked() {
                        cx.copy(shown.clone());
                        ui.close();
                    }
                    if ui.button("Remove from this list").on_hover_text("The folder isn't touched.").clicked() {
                        let f = f.clone();
                        cx.out.push(Action::Settings(Box::new(move |s| s.repo_folders.retain(|x| *x != f))));
                        ui.close();
                    }
                });
            }
            self.add_folder(ui);
        });
    }

    /// The buttons for all and the filters. Comes back with the rows to show.
    fn tool_bar(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Palette) -> Vec<usize> {
        let query = self.filter.trim().to_lowercase();
        let named: Vec<usize> = (0..self.rows.len()).filter(|&i| {
            let r = &self.rows[i];
            query.is_empty() || r.label.to_lowercase().contains(&query) || r.info.as_ref().and_then(|x| x.branch.as_ref()).is_some_and(|b| b.to_lowercase().contains(&query))
        }).collect();
        let shown: Vec<usize> = named.iter().copied().filter(|&i| self.show.has(&self.rows[i])).collect();
        // They act on what's shown, so they say when that isn't everything.
        let which = if shown.len() == self.rows.len() { "all" } else { "shown" };
        let able = |ok: fn(&Overview) -> bool| -> Vec<usize> { shown.iter().copied().filter(|&i| self.rows[i].doing.is_none() && self.rows[i].info.as_ref().is_some_and(ok)).collect() };
        let fetchable = able(|i| i.cannot_fetch().is_none());
        let pullable = able(|i| i.cannot_pull().is_none());
        let pushable = able(Overview::ready_to_push);
        let running = self.bulk.is_some();
        let why = |none: &'static str| if running { "One of these is already going through the repositories." } else { none };
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!running && !fetchable.is_empty(), egui::Button::new(format!("{} Fetch {which}", icon::CLOUD_ARROW_DOWN))).on_hover_text("From every remote of each").on_disabled_hover_text(why("None of these can be fetched.")).clicked() {
                let prune = cx.settings.prune_on_fetch;
                self.start_bulk(cx, &fetchable, ("Fetched", "Fetching"), |_| ops::fetch(&ops::FetchOpts { all: true, prune, ..Default::default() }));
            }
            if ui.add_enabled(!running && !pullable.is_empty(), egui::Button::new(format!("{} Pull {which}", icon::ARROW_LINE_DOWN))).on_hover_text("Fast-forward only, so nothing needs resolving. A repository that can't is left as it is and says so").on_disabled_hover_text(why("None of these can be pulled.")).clicked() {
                self.start_bulk(cx, &pullable, ("Pulled", "Pulling"), |_| ops::pull(ops::PullMode::FfOnly, false));
            }
            if ui.add_enabled(!running && !pushable.is_empty(), egui::Button::new(format!("{} Push {which}…", icon::ARROW_LINE_UP))).on_hover_text("Those with commits to push and nothing to pull first").on_disabled_hover_text(why("None of these has commits ready to push.")).clicked() {
                cx.form(self.push_all_form(&pushable));
            }
            if let Some(b) = &self.bulk {
                ui.add(spinner(14.0));
                ui.label(RichText::new(format!("{} of {}", b.total - b.left.len(), b.total)).color(p.dim));
                if small_button(ui, "Stop").on_hover_text("What's running finishes. The rest isn't started.").clicked() {
                    for path in self.writes.clear() {
                        self.finished(cx, &path, None);
                    }
                }
            }
            ui.separator();
            let reading = self.scan.busy() || self.rows.iter().any(|r| r.reading);
            if small_button(ui, format!("{} Refresh", icon::ARROWS_CLOCKWISE)).on_hover_text("Look through the folder again and read every repository").clicked()
                && let Some(f) = self.loaded.clone()
            {
                self.scan(ui.ctx(), &f);
            }
            if reading {
                ui.add(spinner(14.0));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(input(&mut self.filter).hint_text("Filter by name or branch").desired_width(220.0));
            for (show, name) in Show::EVERY {
                let n = named.iter().filter(|&&i| show.has(&self.rows[i])).count();
                if ui.selectable_label(self.show == show, format!("{name} {n}")).clicked() {
                    self.show = show;
                }
            }
        });
        shown
    }

    fn push_all_form(&self, which: &[usize]) -> FormDialog {
        const LISTED: usize = 12;
        let mut lines: Vec<String> = which.iter().take(LISTED).filter_map(|&i| {
            let (r, o) = (&self.rows[i], self.rows[i].info.as_ref()?);
            Some(format!("{}: {} to {}", r.label, plural(o.ahead as usize, "commit", "commits"), o.upstream.as_deref()?))
        }).collect();
        if which.len() > LISTED {
            lines.push(format!("and {} more", which.len() - LISTED));
        }
        let (tx, paths) = (self.asks.0.clone(), which.iter().map(|&i| self.rows[i].path.clone()).collect::<Vec<_>>());
        let mut f = FormDialog::new(format!("Push {}", plural(which.len(), "repository", "repositories")), "Push").info(lines.join("\n"));
        f.place = self.loaded.as_deref().map(shown_path);
        f.on_submit(move |_| {
            let _ = tx.send(Ask::PushAll(paths.clone()));
            Ok(Vec::new())
        })
    }

    /// `form` about the repository in this row, with what it runs coming back here.
    fn form_for(&self, cx: &mut Cx, i: usize, doing: &'static str, form: FormDialog) {
        let (tx, path) = (self.asks.0.clone(), self.rows[i].path.clone());
        cx.form(form.run_in(shown_path(&path), move |op| {
            let _ = tx.send(Ask::Run(path.clone(), doing, Box::new(op)));
        }));
    }

    fn clicked(&mut self, cx: &mut Cx, c: Click) {
        match c {
            Click::Run(i, doing, op) => {
                self.start(cx, i, doing, *op);
            }
            Click::Read(i) => {
                self.rows[i].outcome = None;
                self.read(&cx.repo.git.clone(), i);
            }
            Click::NewBranch(i) => self.form_for(cx, i, "Creating branch", forms::new_branch(None)),
            Click::Stash(i) => self.form_for(cx, i, "Stashing", forms::stash_form(Vec::new())),
            Click::CheckOut(i) => {
                let Some(o) = &self.rows[i].info else { return };
                let others: Vec<String> = o.branches.iter().filter(|b| Some(*b) != o.branch.as_ref()).cloned().collect();
                let form = FormDialog::new("Check out a branch", "Check out").pick("b", "Branch", others.clone(), "").on_submit(move |v| {
                    let b = v.opt("b").ok_or("Pick a branch.")?;
                    if !others.contains(&b) {
                        return Err(format!("There's no other branch called {b}."));
                    }
                    Ok(vec![Action::Run(ops::checkout(&b))])
                });
                self.form_for(cx, i, "Checking out", form);
            }
            Click::Publish(i) => {
                let Some(o) = &self.rows[i].info else { return };
                let Some(branch) = o.branch.clone() else { return };
                let remotes: Vec<String> = o.remotes.iter().map(|r| r.name.clone()).collect();
                let first = remotes.iter().position(|r| r == "origin").unwrap_or(0);
                let options: Vec<&str> = remotes.iter().map(String::as_str).collect();
                let form = FormDialog::new("Publish branch", "Publish").info(format!("Makes {branch} on the remote, and its upstream.")).choice("remote", "Remote", &options, first).on_submit(move |v| {
                    Ok(vec![Action::Run(ops::push(&ops::PushOpts { remote: v.opt("remote"), refspec: Some(format!("refs/heads/{branch}:refs/heads/{branch}")), set_upstream: true, ..Default::default() }))])
                });
                self.form_for(cx, i, "Publishing", form);
            }
        }
    }

    fn row(&self, ui: &mut Ui, cx: &mut Cx, i: usize, p: &Palette, clicks: &mut Vec<Click>) {
        let r = &self.rows[i];
        let (rect, resp) = keyed_row(ui, ROW, false, p, ("folders-row", &r.path));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, spoken(r)));
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().hline(rect.x_range(), rect.bottom() + 1.0, egui::Stroke::new(1.0, p.border.gamma_multiply(0.6)));
        let [name, branch, upstream, branches, state, actions] = columns(rect);
        let two = |at: Rect, top: &str, top_ink: Color32, below: &str, ink: Color32| {
            let line = |y: f32, h: f32| Rect::from_min_max(pos2(at.left(), at.top() + y), pos2(at.right(), at.top() + y + h));
            paint_text(ui, line(5.0, 19.0), top, prop(13.0), top_ink);
            paint_text(ui, line(24.0, 16.0), below, prop(11.0), ink);
        };
        let last = r.info.as_ref().and_then(|o| o.last_commit.as_ref()).map(|(subject, at)| format!("{} · {subject}", time_label(*at, cx.settings.date_relative)));
        let (below, ink) = match (&r.outcome, &r.error) {
            (Some(Err(e)), _) | (None, Some(e)) => (headline(e).to_string(), p.danger),
            (Some(Ok(note)), _) => (if note.is_empty() { "Done".to_string() } else { note.clone() }, p.good),
            (None, None) => (last.clone().unwrap_or_default(), p.dim),
        };
        two(name, &r.label, p.text, &below, ink);
        if let Some(o) = &r.info {
            let at = gitem_core::util::prefix(&o.head_sha, 8);
            let (b, b2, b_ink) = match (&o.branch, o.op.label()) {
                (Some(b), "") => (b.clone(), String::new(), p.dim),
                (Some(b), op) => (b.clone(), op.to_string(), p.warn),
                (None, "") => ("Detached HEAD".to_string(), format!("at {at}"), p.warn),
                (None, op) => (op.to_string(), format!("at {at}"), p.warn),
            };
            two(branch, &format!("{} {b}", icon::GIT_BRANCH), p.text, &b2, b_ink);
            match &o.upstream {
                Some(u) => {
                    let (sync, ink) = match (o.upstream_gone, o.ahead, o.behind) {
                        (true, ..) => ("gone from the remote".to_string(), p.warn),
                        (_, 0, 0) => ("in sync".to_string(), p.dim),
                        (_, a, 0) => (format!("{} {a} to push", icon::ARROW_UP), p.outgoing()),
                        (_, 0, b) => (format!("{} {b} to pull", icon::ARROW_DOWN), p.incoming()),
                        (_, a, b) => (format!("{} {a} to push  {} {b} to pull", icon::ARROW_UP, icon::ARROW_DOWN), p.warn),
                    };
                    two(upstream, u, p.text, &sync, ink);
                }
                None if o.remotes.is_empty() => two(upstream, "No remote", p.dim, "", p.dim),
                None => two(upstream, "No upstream", p.dim, "", p.dim),
            }
            two(branches, &format!("{} local", o.branches.len()), p.text, &format!("{} remote", o.remote_branches), p.dim);
            let (s, s_ink) = match (o.conflicts, o.changed) {
                (0, 0) => (format!("{} Clean", icon::CHECK_CIRCLE), p.good),
                (0, n) => (format!("{} {n} changed", icon::PENCIL_SIMPLE), p.warn),
                (n, _) => (format!("{} {}", icon::WARNING, plural(n, "conflict", "conflicts")), p.danger),
            };
            two(state, &s, s_ink, &state_detail(o), p.dim);
        } else if r.error.is_none() {
            two(branch, "Reading…", p.dim, "", p.dim);
        }

        let mut side = ui.new_child(UiBuilder::new().max_rect(actions).layout(Layout::right_to_left(Align::Center)));
        self.actions(&mut side, cx, i, rect.width() < COMPACT, p, clicks);

        let resp = resp.on_hover_ui(|ui| {
            ui.set_max_width(560.0);
            ui.label(RichText::new(shown_path(&r.path)).strong());
            for e in [r.outcome.as_ref().and_then(|o| o.as_ref().err()), r.error.as_ref()].into_iter().flatten() {
                ui.label(RichText::new(e).color(p.danger));
            }
            if let Some(l) = &last {
                ui.label(l);
            }
            for m in r.info.iter().flat_map(|o| &o.remotes) {
                ui.label(RichText::new(format!("{}: {}", m.name, gitem_core::util::mask_url_credentials(&m.fetch_url))).color(p.dim));
            }
            ui.label(RichText::new("Click to open it.").small().color(p.dim));
        });
        if resp.clicked() {
            cx.out.push(Action::OpenRepo(r.path.clone().into()));
        }
        resp.context_menu(|ui| self.menu(ui, cx, i, clicks));
    }

    /// Fetch, pull, push and the menu, right to left. While something runs it says that instead.
    fn actions(&self, ui: &mut Ui, cx: &mut Cx, i: usize, compact: bool, p: &Palette, clicks: &mut Vec<Click>) {
        let r = &self.rows[i];
        ui.spacing_mut().item_spacing.x = 4.0;
        let more = ui.menu_button(icon::DOTS_THREE, |ui| self.menu(ui, cx, i, clicks)).response;
        accessible_name(&more, &format!("More for {}", r.label));
        if let Some((doing, started)) = r.doing {
            ui.label(RichText::new(if started { format!("{doing}…") } else { "Waiting…".to_string() }).color(p.dim));
            ui.add(spinner(14.0));
            return;
        }
        let Some(o) = &r.info else {
            if r.error.is_some() && small_button(ui, "Try again").clicked() {
                clicks.push(Click::Read(i));
            }
            return;
        };
        let publish = o.branch.is_some() && o.upstream.is_none();
        let count = |word: &str, n: u32| if n > 0 { format!("{word} {n}") } else { word.to_string() };
        let button = |ui: &mut Ui, glyph: &str, word: String, lit: Option<Color32>, off: Option<&str>, tip: &str| {
            let ink = lit.filter(|_| off.is_none()).map_or_else(|| ui.visuals().text_color(), |c| crate::theme::readable(c, p.text, p.button, 4.5));
            let name = format!("{word} {}", r.label);
            let shown = if compact { word.split_once(' ').map_or("", |(_, n)| n).to_string() } else { word };
            let resp = ui.add_enabled(off.is_none(), egui::Button::new((RichText::new(glyph).color(ink), RichText::new(shown)))).on_hover_text(tip).on_disabled_hover_text(off.unwrap_or_default());
            accessible_name(&resp, &name);
            resp.clicked()
        };
        let push_word = if publish { "Publish".to_string() } else { count("Push", o.ahead) };
        if button(ui, icon::ARROW_LINE_UP, push_word, (o.ahead > 0).then(|| p.outgoing()), o.cannot_push(), if publish { "Make this branch on the remote" } else { "Send this branch's commits to its upstream" }) {
            clicks.push(if publish { Click::Publish(i) } else { Click::Run(i, "Pushing", Box::new(push_op(o))) });
        }
        if button(ui, icon::ARROW_LINE_DOWN, count("Pull", o.behind), (o.behind > 0).then(|| p.incoming()), o.cannot_pull(), "Bring in the upstream's commits, the way Settings says") {
            clicks.push(Click::Run(i, "Pulling", Box::new(ops::pull(crate::app::pull_mode(&cx.settings.pull_mode), cx.settings.pull_autostash))));
        }
        if button(ui, icon::CLOUD_ARROW_DOWN, "Fetch".to_string(), None, o.cannot_fetch(), "Fetch all its remotes") {
            clicks.push(Click::Run(i, "Fetching", Box::new(ops::fetch(&ops::FetchOpts { all: true, prune: cx.settings.prune_on_fetch, ..Default::default() }))));
        }
    }

    fn menu(&self, ui: &mut Ui, cx: &mut Cx, i: usize, clicks: &mut Vec<Click>) {
        let r = &self.rows[i];
        let path = PathBuf::from(&r.path);
        if ui.button("Open repository").clicked() {
            cx.out.push(Action::OpenRepo(path.clone()));
            ui.close();
        }
        if let Some(o) = &r.info {
            ui.separator();
            let busy = r.doing.map(|_| "Something is already running in it.").or(o.cannot_change());
            let one_branch = o.branches.iter().all(|b| Some(b) == o.branch.as_ref()).then_some("It has no other branch.");
            let clean = (!o.is_dirty()).then_some("There are no changes to stash.");
            let unborn = o.head_sha.is_empty().then_some("There are no commits yet.");
            let none = (o.stashes == 0).then_some("It has no stashes.");
            let mut entry = |ui: &mut Ui, name: &str, off: Option<&'static str>, click: Click| {
                if ui.add_enabled(off.is_none(), egui::Button::new(name)).on_disabled_hover_text(off.unwrap_or_default()).clicked() {
                    clicks.push(click);
                    ui.close();
                }
            };
            entry(ui, "Check out a branch…", busy.or(one_branch), Click::CheckOut(i));
            entry(ui, "New branch…", busy.or(unborn), Click::NewBranch(i));
            entry(ui, "Stash changes…", busy.or(clean).or(unborn), Click::Stash(i));
            entry(ui, "Pop the latest stash", busy.or(none), Click::Run(i, "Popping stash", Box::new(ops::stash_apply("stash@{0}", true, false))));
        }
        ui.separator();
        if ui.button("Open terminal").clicked() {
            cx.out.push(Action::OpenTerminal(path.clone(), None));
            ui.close();
        }
        let remote = r.info.as_ref().and_then(|o| o.remotes.iter().find(|m| m.name == "origin").or(o.remotes.first()));
        if let Some(web) = remote.and_then(|m| gitem_core::forge::identify(&m.fetch_url, &cx.settings.custom_hosts)).map(|f| f.web_url())
            && ui.button("Open on remote").on_hover_text(&web).clicked()
        {
            cx.url(web);
            ui.close();
        }
        if ui.button("Copy path").clicked() {
            cx.copy(shown_path(&r.path));
            ui.close();
        }
        if let Some(e) = r.outcome.as_ref().and_then(|o| o.as_ref().err()).or(r.error.as_ref())
            && ui.button("Copy error").clicked()
        {
            cx.copy(e.clone());
            ui.close();
        }
        if ui.button("Refresh").clicked() {
            clicks.push(Click::Read(i));
            ui.close();
        }
    }
}

/// Where each column goes: name, branch, upstream, branches, state, actions.
fn columns(rect: Rect) -> [Rect; 6] {
    let actions = if rect.width() < COMPACT { ACTIONS_COMPACT_W } else { ACTIONS_W };
    let room = rect.width() - actions - 20.0;
    let mut x = rect.left() + 10.0;
    let mut next = |w: f32| {
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w - 10.0, rect.height()));
        x += w;
        r
    };
    let [a, b, c, d, e] = [0.29, 0.21, 0.22, 0.11, 0.17].map(|f| next(room * f));
    [a, b, c, d, e, Rect::from_min_max(pos2(rect.right() - actions - 6.0, rect.top()), pos2(rect.right() - 6.0, rect.bottom()))]
}

fn headings(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), egui::Sense::hover());
    for (at, name) in columns(rect).into_iter().zip(["Repository", "Branch", "Upstream", "Branches", "Changes"]) {
        paint_text(ui, at, name, prop(11.5), p.dim);
    }
}

fn state_detail(o: &Overview) -> String {
    [(o.staged, "staged"), (o.unstaged, "unstaged"), (o.untracked, "untracked")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| format!("{n} {word}"))
        .chain((o.stashes > 0).then(|| plural(o.stashes, "stash", "stashes")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The whole row in words: what's painted has no text a screen reader could find.
fn spoken(r: &Row) -> String {
    let mut parts = vec![r.label.clone()];
    if let Some(o) = &r.info {
        parts.push(o.branch.clone().unwrap_or_else(|| "detached HEAD".to_string()));
        parts.push(match &o.upstream {
            Some(u) if o.upstream_gone => format!("upstream {u}, gone from the remote"),
            Some(u) => format!("upstream {u}, {} to push, {} to pull", o.ahead, o.behind),
            None => "no upstream".to_string(),
        });
        parts.push(format!("{} local and {} remote branches", o.branches.len(), o.remote_branches));
        parts.push(if o.is_dirty() { format!("{} changed", o.changed) } else { "clean".to_string() });
        parts.extend(Some(state_detail(o)).filter(|s| !s.is_empty()));
        parts.extend(Some(o.op.label().to_string()).filter(|s| !s.is_empty()));
    }
    match (&r.outcome, &r.error) {
        (Some(Err(e)), _) | (None, Some(e)) => parts.push(headline(e).to_string()),
        (Some(Ok(note)), _) if !note.is_empty() => parts.push(note.clone()),
        _ => {}
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_shown_for_an_error_is_the_one_that_says_why() {
        assert_eq!(headline("To ../r.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to '../r.git'\nhint: Updates were rejected"), "! [rejected]        main -> main (fetch first)");
        assert_eq!(headline("hint: Diverging branches can't be fast-forwarded\nfatal: Not possible to fast-forward, aborting."), "fatal: Not possible to fast-forward, aborting.");
        assert_eq!(headline("something else\n\n"), "something else");
        assert_eq!(headline(""), "It didn't work.");
    }

    #[test]
    fn columns_keep_in_order_and_clear_of_the_buttons() {
        for w in [MIN_W, COMPACT, 1400.0, 2600.0] {
            let c = columns(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, ROW)));
            assert!(c.windows(2).all(|x| x[0].right() <= x[1].left()), "{w}: {c:?}");
        }
    }
}
