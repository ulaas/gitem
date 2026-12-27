//! The Folders page through the real UI, checked with git. Remotes are bare repositories beside it.
gitem_testenv::isolate!();

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::vec2;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, HarnessBuilder};
use gitem::action::Action;
use gitem::app::GitemApp;
use gitem::views::Tab;
use gitem_core::GitExe;
use gitem_core::settings::Settings;

const PATIENCE: Duration = Duration::from_secs(180);

struct Fx {
    _dir: tempfile::TempDir,
    top: PathBuf,
    git: GitExe,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        std::fs::create_dir(top.join("work")).unwrap();
        Self { _dir: dir, top, git: GitExe::discover(None).unwrap() }
    }
    fn work(&self, name: &str) -> PathBuf {
        self.top.join("work").join(name)
    }
    fn git(&self, at: &Path, args: &[&str]) -> String {
        self.git.run(Some(at), args).unwrap_or_else(|e| panic!("git {args:?}: {e}")).text().trim().to_string()
    }
    fn commit(&self, at: &Path, file: &str, text: &str) {
        std::fs::write(at.join(file), text).unwrap();
        self.git(at, &["add", "-A"]);
        self.git(at, &["commit", "-q", "-m", text.trim()]);
    }
    /// One with a remote of its own that it's in step with.
    fn repo(&self, name: &str) -> PathBuf {
        let r = self.work(name);
        std::fs::create_dir_all(&r).unwrap();
        self.git(&r, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "T"), ("user.email", "t@example.com"), ("core.autocrlf", "false")] {
            self.git(&r, &["config", k, v]);
        }
        self.commit(&r, "a.txt", "first\n");
        self.git(&self.top, &["init", "-q", "--bare", "-b", "main", &format!("{name}.git")]);
        self.git(&r, &["remote", "add", "origin", &format!("../../{name}.git")]);
        self.git(&r, &["push", "-q", "-u", "origin", "main"]);
        r
    }
    /// A commit on the remote that `r` hasn't fetched. Comes back with its hash.
    fn move_remote(&self, r: &Path, file: &str) -> String {
        let old = self.git(r, &["rev-parse", "HEAD"]);
        self.commit(r, file, "from elsewhere\n");
        let new = self.git(r, &["rev-parse", "HEAD"]);
        self.git(r, &["push", "-q", "origin", "main"]);
        self.git(r, &["reset", "-q", "--hard", &old]);
        self.git(r, &["update-ref", "refs/remotes/origin/main", &old]);
        new
    }
    fn on_remote(&self, name: &str, branch: &str) -> String {
        self.git(&self.top, &[&format!("--git-dir={name}.git"), "rev-parse", branch])
    }
    fn head(&self, r: &Path) -> String {
        self.git(r, &["rev-parse", "HEAD"])
    }
    fn harness(&self, open: Option<PathBuf>) -> Harness<'static, GitemApp> {
        let ctx = egui::Context::default();
        let settings = Settings { details_on_open: false, repo_folders: vec![self.top.join("work").to_string_lossy().replace('\\', "/")], ..Default::default() };
        let mut app = GitemApp::with_settings(&ctx, settings);
        app.git = Ok(self.git.clone());
        let mut open = open;
        let builder: HarnessBuilder<GitemApp> = Harness::builder().allow_missing_glyphs().with_size(vec2(1500.0, 940.0)).with_max_steps(5);
        builder.build_ui_state(
            move |ui, app: &mut GitemApp| {
                if let Some(p) = open.take() {
                    let c = ui.ctx().clone();
                    app.open_repo(&c, &p, false);
                }
                app.frame(ui);
            },
            app,
        )
    }
}

fn wait(h: &mut Harness<GitemApp>, text: &str) {
    let t = Instant::now();
    while h.query_all_by_label_contains(text).next().is_none() {
        h.step();
        assert!(t.elapsed() < PATIENCE, "never showed {text:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(h: &mut Harness<GitemApp>, label: &str) {
    wait(h, label);
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label(label).click();
    h.step();
    h.step();
}

fn settle(h: &mut Harness<GitemApp>) {
    let t = Instant::now();
    let mut quiet = 0;
    while quiet < 5 {
        h.step();
        quiet = if gitem::task::running(&h.ctx) == 0 && h.state().ops_idle() { quiet + 1 } else { 0 };
        assert!(t.elapsed() < PATIENCE, "background work never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_folder_shows_every_repository_and_syncs_each_with_none_open() {
    let f = Fx::new();
    let (alpha, beta, gamma) = (f.repo("alpha"), f.repo("beta"), f.repo("gamma"));
    let theirs = f.move_remote(&alpha, "b.txt");
    f.commit(&beta, "a.txt", "ours\n");
    f.git(&gamma, &["branch", "side"]);
    f.git(&gamma, &["switch", "-q", "-c", "topic"]);
    std::fs::write(gamma.join("new.txt"), "x\n").unwrap();
    std::fs::create_dir(f.work("not-a-repo")).unwrap();

    let mut h = f.harness(None);
    click(&mut h, "Repository folders");
    wait(&mut h, "alpha, main, upstream origin/main, 0 to push, 0 to pull, 1 local and 1 remote branches, clean");
    wait(&mut h, "beta, main, upstream origin/main, 1 to push, 0 to pull");
    wait(&mut h, "gamma, topic, no upstream, 3 local and 1 remote branches, 1 changed, 1 untracked");
    assert!(h.query_by_label_contains("not-a-repo").is_none());

    click(&mut h, "Fetch alpha");
    wait(&mut h, "alpha, main, upstream origin/main, 0 to push, 1 to pull");
    click(&mut h, "Pull 1 alpha");
    settle(&mut h);
    assert_eq!(f.head(&alpha), theirs);

    click(&mut h, "Push 1 beta");
    settle(&mut h);
    assert_eq!(f.on_remote("beta", "main"), f.head(&beta));
    wait(&mut h, "beta, main, upstream origin/main, 0 to push, 0 to pull");

    click(&mut h, "Publish gamma");
    click(&mut h, "Publish");
    wait(&mut h, "gamma, topic, upstream origin/topic");
    assert_eq!(f.on_remote("gamma", "topic"), f.head(&gamma));
    assert!(h.state().repos.is_empty() && h.state().errors_showing().is_empty());

    // The filters count, and leave out what doesn't match.
    click(&mut h, "Changed 1");
    h.step();
    assert!(h.query_by_label_contains("gamma, ").is_some() && h.query_by_label_contains("alpha, ").is_none());
}

#[test]
fn all_of_them_at_once_and_a_failure_stays_in_its_row() {
    let f = Fx::new();
    let (alpha, beta, gamma) = (f.repo("alpha"), f.repo("beta"), f.repo("gamma"));
    let theirs = f.move_remote(&alpha, "b.txt");
    // This one went two ways, so it can't be fast-forwarded.
    f.move_remote(&beta, "b.txt");
    f.commit(&beta, "c.txt", "ours\n");
    let ours = f.head(&beta);
    f.commit(&gamma, "c.txt", "ours\n");

    let mut h = f.harness(None);
    click(&mut h, "Repository folders");
    wait(&mut h, "gamma, main, upstream origin/main, 1 to push");
    settle(&mut h);
    click(&mut h, &format!("{} Pull all", gitem::chrome::icon::ARROW_LINE_DOWN));
    settle(&mut h);
    assert_eq!(f.head(&alpha), theirs);
    assert_eq!(f.head(&beta), ours, "left as it was");
    wait(&mut h, "Needs attention 1");
    assert!(h.query_all_by_label_contains("fatal: Not possible to fast-forward").next().is_some());
    assert!(h.state().errors_showing().is_empty(), "the dialog's fixes would act on another repository");

    // Only gamma: beta has something to pull first.
    let before = f.on_remote("beta", "main");
    click(&mut h, &format!("{} Push all…", gitem::chrome::icon::ARROW_LINE_UP));
    wait(&mut h, "gamma: 1 commit to origin/main");
    assert_ne!(f.on_remote("gamma", "main"), f.head(&gamma), "it asks first");
    click(&mut h, "Push");
    settle(&mut h);
    assert_eq!(f.on_remote("gamma", "main"), f.head(&gamma));
    assert_eq!(f.on_remote("beta", "main"), before);
}

/// A dialog from a row is about that row, whatever repository is open.
#[test]
fn a_dialog_from_a_row_acts_on_that_repository_and_not_on_the_open_one() {
    let f = Fx::new();
    let (alpha, beta) = (f.repo("alpha"), f.repo("beta"));
    let mut h = f.harness(Some(alpha.clone()));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().apply_action(&ctx, Action::OpenTab(Tab::Folders(Box::default())));
    wait(&mut h, "beta, main, upstream");
    click(&mut h, "More for beta");
    click(&mut h, "New branch…");
    wait(&mut h, "Branch name");
    h.state_mut().form_set_for_test("name", "from-the-row");
    click(&mut h, "Create");
    wait(&mut h, "beta, from-the-row, ");
    assert_eq!(f.git(&beta, &["branch", "--show-current"]), "from-the-row");
    assert_eq!(f.git(&alpha, &["branch", "--format=%(refname:short)"]), "main");

    click(&mut h, "More for beta");
    click(&mut h, "Check out a branch…");
    wait(&mut h, "In ");
    h.state_mut().form_set_for_test("b", "main");
    click(&mut h, "Check out");
    wait(&mut h, "beta, main, ");
    assert_eq!(f.git(&beta, &["branch", "--show-current"]), "main");
}
