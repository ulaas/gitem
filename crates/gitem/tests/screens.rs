//! Pictures of what `--shot` can't reach: dialogs, open menus, keyboard focus, and views filled
//! with fake data from a mock host on localhost. Opt-in, as it only writes files for someone to
//! look at and asserts nothing about them:
//!
//! ```text
//! SCREENS_OUT=some/scratch/folder cargo test -p gitem --test screens -- --ignored --test-threads=1
//! SCREENS_ONLY=launchpad,more ... to draw just those
//! ```
//!
//! Each picture goes through kittest's wgpu renderer, in this binary's scratch settings and
//! secret store, so what's drawn is egui's output for that frame. Clicks are kittest's synthetic
//! input, and hover is only what the last click left behind.
gitem_testenv::isolate!();

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::vec2;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, HarnessBuilder};
use gitem::app::GitemApp;
use gitem::views::Tab;
use gitem_core::GitExe;
use gitem_core::forge::{ForgeKind, identify};
use gitem_core::repo::DiffSource;
use gitem_core::settings::{CustomHost, Settings, ThemeChoice};
use serde_json::{Value, json};

const PATIENCE: Duration = Duration::from_secs(40);

fn pr(number: u64, head: &str, title: &str, draft: bool) -> Value {
    json!({"number":number,"title":title,"html_url":format!("http://127.0.0.1:9/pulls/{number}"),"user":{"login":if number.is_multiple_of(2) {"me"} else {"someone-else"}},"state":"open","created_at":"2026-10-01T10:00:00Z","updated_at":"2026-11-01T10:00:00Z","draft":draft,"mergeable":number != 12,
        "head":{"ref":head,"repo":{"full_name":"o/r"}},"base":{"ref":"main","repo":{"full_name":"o/r"}}})
}

/// A host on localhost with made-up pull requests. It only answers what Launchpad reads.
fn fake_host() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { return };
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                if r.read_line(&mut first).is_err() {
                    return;
                }
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).is_err() || h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':')
                        && k.eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut b = vec![0u8; len];
                let _ = r.read_exact(&mut b);
                let page_one = !path.contains("page=2");
                let route = path.split('?').next().unwrap_or("");
                if route == "/api/v1/repos/o/r/pulls/7.diff" {
                    let diff = "diff --git a/src/parse.rs b/src/parse.rs\n--- a/src/parse.rs\n+++ b/src/parse.rs\n@@ -10,4 +10,6 @@ fn width(c: char) -> usize {\n     match c {\n-        _ => 1,\n+        '\\u{1100}'..='\\u{115F}' => 2,\n+        '\\u{3000}'..='\\u{9FFF}' => 2,\n+        _ => 1,\n     }\n }\n";
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{diff}", diff.len());
                    return;
                }
                let body = match route {
                    "/api/v1/user" => json!({"login":"me"}),
                    "/api/v1/repos/o/r/pulls/7" => json!({"head":{"sha":"headsha"},"base":{"sha":"basesha"}}),
                    "/api/v1/repos/o/r/pulls/7/files" => json!([{"filename":"src/parse.rs","status":"changed","additions":3,"deletions":1},{"filename":"README.md","status":"changed","additions":1,"deletions":0}]),
                    "/api/v1/repos/o/r/commits/headsha/statuses" => json!([{"context":"build / windows","status":"success","description":"Passed in 4m","target_url":"http://127.0.0.1:9/ci/1"},{"context":"test / linux","status":"failure","description":"2 tests failed","target_url":"http://127.0.0.1:9/ci/2"},{"context":"lint","status":"pending","description":"Waiting","target_url":""}]),
                    "/api/v1/repos/o/r/issues/7/comments" => json!([{"user":{"login":"bea"},"body":"Could this handle combining marks as well? They come up in the Vietnamese test file.","created_at":"2026-11-02T10:00:00Z"}]),
                    "/api/v1/repos/o/r/pulls/7/reviews" => json!([{"id":1,"user":{"login":"cy"},"state":"REQUEST_CHANGES","body":"The width table needs a test.","comments_count":1,"submitted_at":"2026-11-03T10:00:00Z"}]),
                    "/api/v1/repos/o/r/pulls/7/reviews/1/comments" => json!([{"id":61,"user":{"login":"cy"},"body":"What about zero-width joiners?","path":"src/parse.rs","position":12,"created_at":"2026-11-03T10:00:01Z"}]),
                    "/api/v3/user" => json!({"login":"me"}),
                    "/api/v3/repos/o/r/pulls/7" => json!({"head":{"sha":"headsha"},"base":{"sha":"basesha"}}),
                    "/api/v3/repos/o/r/pulls/7/files" => json!([{"filename":"src/parse.rs","status":"modified","additions":3,"deletions":1,"patch":"@@ -10,4 +10,6 @@\n     match c {\n-        _ => 1,\n+        _ => 2,"}]),
                    "/api/v3/repos/o/r/issues/7/comments" => json!([{"id":1,"user":{"login":"bea"},"body":"Could this handle combining marks as well?","created_at":"2026-11-02T10:00:00Z"}]),
                    "/api/v3/repos/o/r/pulls/7/comments" => json!([
                        {"id":31,"user":{"login":"cy"},"body":"Why 2 here and not the table's width?","path":"src/parse.rs","line":11,"created_at":"2026-11-03T10:00:00Z"},
                        {"id":32,"in_reply_to_id":31,"user":{"login":"me"},"body":"The table only covers Hangul so far.","path":"src/parse.rs","line":11,"created_at":"2026-11-03T11:00:00Z"},
                        {"id":33,"in_reply_to_id":31,"user":{"login":"cy"},"body":"Fair. A test for it, then?","path":"src/parse.rs","line":11,"created_at":"2026-11-03T12:00:00Z"},
                        {"id":40,"user":{"login":"bea"},"body":"This could use a comment saying where the ranges come from.","path":"src/parse.rs","line":12,"created_at":"2026-11-04T09:00:00Z"},
                    ]),
                    "/api/v3/repos/o/r/commits/headsha/check-runs" => json!({"check_runs":[]}),
                    "/api/v3/repos/o/r/commits/headsha/status" => json!({"statuses":[]}),
                    "/api/v4/merge_requests" => json!([{"iid":5,"title":"Move the settings file","web_url":"http://127.0.0.1:9/team/app/-/merge_requests/5","author":{"username":"me"},"references":{"full":"team/app!5"},"source_branch":"settings","target_branch":"main","updated_at":"2026-11-01T10:00:00Z"}]),
                    "/api/v1/repos/issues/search" => json!([{"number":41,"title":"Add the new tokenizer","html_url":"http://127.0.0.1:9/o/other/41","user":{"login":"me"},"state":"open","repository":{"full_name":"o/other"}},{"number":3,"title":"Support long paths on Windows","html_url":"http://127.0.0.1:9/team/app/3","user":{"login":"bea"},"state":"open","repository":{"full_name":"team/app"},"pull_request":{"draft":true}}]),
                    "/api/v1/repos/o/r/pulls" if page_one => {
                        let mut fork = pr(15, "from-a-fork", "Someone else's fork", false);
                        fork["head"]["repo"]["full_name"] = json!("them/r");
                        json!([pr(7, "topic", "Teach the parser about wide characters", false), pr(9, "fix/long-branch-name-that-keeps-on-going", "Fix the thing that broke when a very long title like this one has to fit in a card", false), pr(12, "draft-work", "Sketch a new layout", true), fork])
                    },
                    "/api/v1/repos/o/r/issues" if page_one => json!([{"number":3,"title":"Crash when opening a file","state":"open","html_url":"http://127.0.0.1:9/issues/3","user":{"login":"someone-else"},"labels":[{"name":"bug","color":"ff0000"}]}]),
                    _ => json!([]),
                };
                let body = body.to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    base
}

struct Fx {
    _dir: tempfile::TempDir,
    top: PathBuf,
    root: PathBuf,
    git: GitExe,
}

fn run(git: &GitExe, dir: &Path, args: &[&str]) -> String {
    git.run(Some(dir), args).unwrap_or_else(|e| panic!("git {args:?}: {e}")).text()
}

fn make_repo(git: &GitExe, root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    run(git, root, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "Test User"), ("user.email", "test@example.invalid"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        run(git, root, &["config", k, v]);
    }
    std::fs::create_dir_all(root.join("src/deep/er")).unwrap();
    std::fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(root.join("src/lib.rs"), "fn main() {\n    println!(\"hi\");\n}\n".repeat(30)).unwrap();
    std::fs::write(root.join("src/deep/er/data.json"), "{\"k\": 1}\n".repeat(400)).unwrap();
    run(git, root, &["add", "-A"]);
    run(git, root, &["commit", "-q", "-m", "First commit\n\nWith a body that says why."]);
    for i in 0..6 {
        std::fs::write(root.join("a.txt"), format!("one\ntwo {i}\nthree\n")).unwrap();
        run(git, root, &["add", "-A"]);
        run(git, root, &["commit", "-q", "-m", &format!("Change a.txt, step {i}")]);
    }
    run(git, root, &["tag", "v1.0"]);
    run(git, root, &["branch", "topic"]);
    run(git, root, &["branch", "team/alpha/one"]);
    run(git, root, &["branch", "team/alpha/two"]);
    run(git, root, &["branch", "team/beta/three"]);
    std::fs::write(root.join("a.txt"), "one\ntwo changed\nthree\nand four, with a line long enough that it has to wrap around in any pane this window can give it, and then it goes on a little more so there is no doubt at all\n中文宽字符测试的一行文字,它足够长以至于在任何窗格中都必须换行显示,这样才能看到每个字符是否都被完整地画出来而没有被下一行遮住或者裁掉。日本語の全角文字も同じように折り返されるはずです。\n").unwrap();
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        let git = GitExe::discover(None).unwrap();
        gitem::svg::use_renderer(env!("CARGO_BIN_EXE_gitem"));
        let root = top.join("repo");
        make_repo(&git, &root);
        Self { _dir: dir, top, root, git }
    }

    fn harness(&self, tweak: impl FnOnce(&mut Settings), extra: Vec<PathBuf>) -> Harness<'static, GitemApp> {
        let mut settings = Settings { details_on_open: false, ..Default::default() };
        tweak(&mut settings);
        let ctx = egui::Context::default();
        let mut app = GitemApp::with_settings(&ctx, settings);
        app.git = Ok(self.git.clone());
        let root = self.root.clone();
        let mut opened = false;
        let builder: HarnessBuilder<GitemApp> = Harness::builder().allow_missing_glyphs().with_size(vec2(1280.0, 800.0)).with_max_steps(5);
        let mut h = builder.build_ui_state(
            move |ui, app: &mut GitemApp| {
                if !opened {
                    opened = true;
                    let c = ui.ctx().clone();
                    // `with_settings` gave them to the other context, which isn't drawn.
                    gitem::theme::install_fonts(&c);
                    for p in &extra {
                        app.open_repo(&c, p, false);
                    }
                    app.open_repo(&c, &root, false);
                }
                app.frame(ui);
            },
            app,
        );
        let t = Instant::now();
        while !h.state().repos.first().is_some_and(|r| r.data.status.get().is_some() && r.data.refs.get().is_some()) {
            h.step();
            assert!(t.elapsed() < PATIENCE, "the repository never loaded");
            std::thread::sleep(Duration::from_millis(10));
        }
        quiet(&mut h);
        h
    }
}

fn quiet(h: &mut Harness<GitemApp>) {
    let t = Instant::now();
    let mut frames = 0;
    while frames < 6 {
        h.step();
        frames = if gitem::task::running(&h.ctx) == 0 && h.state().ops_idle() { frames + 1 } else { 0 };
        assert!(t.elapsed() < PATIENCE, "background work never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(h: &mut Harness<GitemApp>, label: &str) {
    let t = Instant::now();
    while h.query_all_by_label_contains(label).next().is_none() {
        h.step();
        assert!(t.elapsed() < PATIENCE, "nothing labelled {label:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A dialog takes no clicks for a moment after it appears.
fn settle_a_moment(h: &mut Harness<GitemApp>) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(260) {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn click(h: &mut Harness<GitemApp>, label: &str) {
    wait_for(h, label);
    settle_a_moment(h);
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no exact label {label:?}")).click();
    h.step();
    h.step();
    h.step();
}

fn open(h: &mut Harness<GitemApp>, tab: Tab) {
    h.state_mut().repos[0].open_tab(tab);
    quiet(h);
    settle_a_moment(h);
}

struct Out {
    dir: PathBuf,
    theme: &'static str,
}

impl Out {
    fn save(&self, h: &mut Harness<GitemApp>, name: &str) {
        h.step();
        let img = h.render().expect("wgpu render");
        let path = self.dir.join(format!("{name}-{}.png", self.theme));
        img.save(&path).unwrap();
        eprintln!("wrote {}", path.display());
    }
}

fn wanted(name: &str) -> bool {
    std::env::var("SCREENS_ONLY").map_or(true, |only| only.split(',').any(|o| o == name))
}

fn scene_set(out: &Out, theme: ThemeChoice) {
    let f = Fx::new();
    let set = move |s: &mut Settings| {
        s.theme = theme;
    };
    if wanted("norepo") {
        // Nothing open: the welcome page, its palette, and its two pages.
        let mut settings = Settings { details_on_open: false, theme, recent_repos: vec![f.root.to_string_lossy().replace('\\', "/")], ..Default::default() };
        settings.custom_hosts = vec![];
        let ctx = egui::Context::default();
        let mut app = GitemApp::with_settings(&ctx, settings);
        app.git = Ok(f.git.clone());
        let builder: HarnessBuilder<GitemApp> = Harness::builder().allow_missing_glyphs().with_size(vec2(1280.0, 800.0)).with_max_steps(5);
        let mut fonts = false;
        let mut h = builder.build_ui_state(
            move |ui, app: &mut GitemApp| {
                if !std::mem::replace(&mut fonts, true) {
                    gitem::theme::install_fonts(ui.ctx());
                }
                app.frame(ui);
            },
            app,
        );
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-welcome");
        h.state_mut().apply_about_for_test();
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-about");
        h.key_press(egui::Key::Escape);
        settle_a_moment(&mut h);
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::OpenTab(Tab::Settings(Box::new(gitem::views::settings::SettingsView::on_page("Workflow")))));
        settle_a_moment(&mut h);
        h.get_by_label("Check now").scroll_to_me();
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-settings-workflow");
        // Under the pointer, the mark in the title bar answers like the buttons beside it.
        let at = h.get_by_label("About gitem").rect().center();
        h.event(egui::Event::PointerMoved(at));
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-logo-hover");
        h.event(egui::Event::PointerMoved(egui::pos2(640.0, 400.0)));
        h.get_by_label_contains("Back to the start").click();
        settle_a_moment(&mut h);
        h.state_mut().open_palette_with("");
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-palette");
        h.state_mut().open_palette_with("/x");
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-palette-files");
        h.state_mut().open_palette_with("");
        click(&mut h, "Pull Requests I'm In");
        settle_a_moment(&mut h);
        out.save(&mut h, "norepo-everything");
    }
    if wanted("10d") {
        // Hunks to pick, a drawing, its diff, branches picked, and the model's settings and form.
        let lines: Vec<String> = (1..=40).map(|i| format!("line {i}")).collect();
        std::fs::write(f.root.join("h.txt"), lines.join("\n") + "\n").unwrap();
        std::fs::write(f.root.join("drawing.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" rx="8" fill="#2563eb"/><circle cx="80" cy="45" r="30" fill="#fbbf24"/><text x="10" y="20">A label</text></svg>"##).unwrap();
        run(&f.git, &f.root, &["add", "h.txt", "drawing.svg"]);
        run(&f.git, &f.root, &["commit", "-q", "-m", "drawing and lines"]);
        let mut changed = lines.clone();
        changed[3] = "early change".to_string();
        changed[30] = "late change".to_string();
        std::fs::write(f.root.join("h.txt"), changed.join("\n") + "\n").unwrap();
        std::fs::write(f.root.join("drawing.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" rx="8" fill="#16a34a"/><circle cx="80" cy="45" r="30" fill="#fbbf24"/><text x="10" y="20">A label</text></svg>"##).unwrap();
        let mut h = f.harness(move |s: &mut Settings| {
            s.theme = theme;
            s.branch_model.enabled = true;
        }, vec![]);
        open(&mut h, Tab::StashHunks(Box::default()));
        wait_for(&mut h, "h.txt: lines");
        settle_a_moment(&mut h);
        let first = h.query_all_by_label_contains("h.txt: lines").next().unwrap().accesskit_node().label().unwrap().to_string();
        click(&mut h, &first);
        settle_a_moment(&mut h);
        out.save(&mut h, "stashhunks");
        open(&mut h, Tab::file("drawing.svg", None, None));
        wait_for(&mut h, "Picture");
        quiet(&mut h);
        settle_a_moment(&mut h);
        out.save(&mut h, "svgfile");
        open(&mut h, Tab::diff(DiffSource::Unstaged, Some("drawing.svg".to_string())));
        wait_for(&mut h, "Pictures");
        click(&mut h, "Pictures");
        quiet(&mut h);
        settle_a_moment(&mut h);
        out.save(&mut h, "svgdiff");
        open(&mut h, Tab::home());
        settle_a_moment(&mut h);
        out.save(&mut h, "modelhome");
        h.query_all_by_label("one").next().unwrap().click_modifiers(egui::Modifiers::COMMAND);
        h.step();
        h.query_all_by_label("two").next().unwrap().click_modifiers(egui::Modifiers::COMMAND);
        h.step();
        settle_a_moment(&mut h);
        out.save(&mut h, "pickedbranches");
        h.state_mut().open_palette_with("Finish");
        settle_a_moment(&mut h);
        out.save(&mut h, "modelpalette");
        let ctx = h.ctx.clone();
        let model = gitem_core::branchmodel::BranchModel { enabled: true, ..Default::default() };
        h.state_mut().open_palette_with("");
        h.key_press(egui::Key::Escape);
        h.step();
        let form = gitem::forms::start_branch(&model, gitem_core::branchmodel::Kind::Feature, &h.state().repos[0].data);
        h.state_mut().apply_action(&ctx, gitem::action::Action::Form(form));
        settle_a_moment(&mut h);
        out.save(&mut h, "modelstart");
        run(&f.git, &f.root, &["checkout", "--", "h.txt", "drawing.svg"]);
    }
    if wanted("wip") {
        let mut h = f.harness(move |s: &mut Settings| {
            s.theme = theme;
            s.wip_in_details = true;
        }, vec![]);
        settle_a_moment(&mut h);
        click(&mut h, "Work in progress");
        quiet(&mut h);
        settle_a_moment(&mut h);
        out.save(&mut h, "wipdetails");
    }
    if wanted("below") {
        let mut h = f.harness(move |s: &mut Settings| {
            s.theme = theme;
            s.details_below = true;
        }, vec![]);
        settle_a_moment(&mut h);
        click(&mut h, "Change a.txt, step 3");
        quiet(&mut h);
        settle_a_moment(&mut h);
        out.save(&mut h, "details-below");
    }
    if wanted("rail") {
        let mut h = f.harness(move |s: &mut Settings| {
            s.theme = theme;
            s.rail_labels = true;
        }, vec![]);
        settle_a_moment(&mut h);
        out.save(&mut h, "rail-names");
        let mut h = f.harness(move |s: &mut Settings| {
            s.theme = theme;
            s.rail_labels = true;
            s.rail_full = true;
        }, vec![]);
        settle_a_moment(&mut h);
        out.save(&mut h, "rail-names-all");
    }
    if wanted("form") {
        let mut h = f.harness(set, vec![]);
        h.state_mut().repos[0].open_tab(Tab::graph());
        quiet(&mut h);
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::Form(gitem::forms::reset_form("HEAD~1".into())));
        settle_a_moment(&mut h);
        out.save(&mut h, "form");
    }
    if wanted("switch") {
        let mut h = f.harness(set, vec![]);
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::Form(gitem::forms::switch_with_changes("topic".into(), vec!["a.txt".into(), "src/lib.rs".into()])));
        settle_a_moment(&mut h);
        out.save(&mut h, "switch");
    }
    if wanted("scan") {
        let mut h = f.harness(set, vec![]);
        let top = f.top.join("scan");
        for n in ["one", "deep/er/two"] {
            if !top.join(n).exists() {
                make_repo(&f.git, &top.join(n));
            }
        }
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::ScanRepos(top));
        wait_for(&mut h, "deep/er/two");
        settle_a_moment(&mut h);
        out.save(&mut h, "scan");
    }
    if wanted("folders") {
        let mut h = f.harness(set, vec![]);
        h.state_mut().settings.repo_folders = vec![folder_of_repos(&f.git, f.root.parent().unwrap())];
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::OpenTab(Tab::Folders(Box::default())));
        wait_for(&mut h, "Push 1");
        settle_a_moment(&mut h);
        out.save(&mut h, "folders");
    }
    if wanted("confirm") {
        let mut h = f.harness(set, vec![]);
        // The close dialog's sibling: a danger form opened by name.
        h.state_mut().repos[0].open_tab(Tab::Worktrees(Box::default()));
        quiet(&mut h);
        let c = gitem::action::Action::Confirm { title: "Discard all changes".into(), body: "This deletes the changes in 1 file. They can't be brought back.".into(), label: "Discard".into(), op: gitem_core::ops::discard_paths(&["a.txt".to_string()]) };
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, c);
        settle_a_moment(&mut h);
        out.save(&mut h, "confirm");
    }
    if wanted("more") {
        let mut h = f.harness(set, vec![]);
        click(&mut h, "More");
        settle_a_moment(&mut h);
        out.save(&mut h, "more");
    }
    if wanted("filters") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::graph());
        let label = format!("Filters {}", gitem::chrome::icon::CARET_DOWN);
        click(&mut h, &label);
        settle_a_moment(&mut h);
        out.save(&mut h, "filters");
    }
    if wanted("help") {
        let mut h = f.harness(set, vec![]);
        h.key_press(egui::Key::F1);
        settle_a_moment(&mut h);
        out.save(&mut h, "help");
    }
    if wanted("focus") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::graph());
        for presses in [4, 12] {
            for _ in 0..presses {
                h.key_press(egui::Key::Tab);
            }
            out.save(&mut h, &format!("focus{presses}"));
        }
    }
    if wanted("ide") {
        let mut h = f.harness(|s| { set(s); s.ide_mode = true; }, vec![]);
        open(&mut h, Tab::editor("a.txt", None, true));
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::Layout(gitem::layouts::Preset::Ide));
        quiet(&mut h);
        out.save(&mut h, "ide-layout");
        // The tab's menu, from a right-click on its title.
        let d = &h.state().repos[0].dock;
        let path = d.find_tab_from(|t| t.key() == "edit:a.txt").expect("the editor tab");
        let id = gitem::app::dock_tab_id(egui_dock::NodePath { surface: path.surface, node: path.node }, path.tab.0);
        let at = h.ctx.read_response(id).expect("the tab was drawn").rect.center();
        h.event(egui::Event::PointerMoved(at));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        }
        h.step();
        h.step();
        out.save(&mut h, "tab-menu");
        h.key_press(egui::Key::Escape);
        h.step();
        // A tab dragged over the Console's pane, still held: where it would land is drawn.
        let console = h.state().repos[0].dock.iter_leaves().find(|(_, l)| l.tabs.iter().any(|t| t.key() == "console")).map(|(_, l)| l.rect).expect("the console pane");
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        h.step();
        let to = console.center() + egui::vec2(console.width() * 0.3, 0.0);
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            h.event(egui::Event::PointerMoved(at + (to - at) * t));
            h.step();
        }
        out.save(&mut h, "tab-drag");
        // Over the middle button: dropped there, it joins the Console's pane.
        for i in 1..=4 {
            h.event(egui::Event::PointerMoved(to + (console.center() - to) * (i as f32 / 4.0)));
            h.step();
        }
        out.save(&mut h, "tab-drag-center");
        let to = console.center();
        h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        h.step();
        h.step();
        out.save(&mut h, "tab-dropped");
        h.key_press(egui::Key::Escape);
        h.key_press_modifiers(egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT), egui::Key::M);
        quiet(&mut h);
        out.save(&mut h, "zoomed");
    }
    if wanted("editor") {
        let code: String = (0..60)
            .map(|i| match i % 6 {
                0 => format!("/// Item {i}, with a comment long enough that wrapping has to break it over two rows or more in this pane.\n"),
                1 => format!("pub fn item_{i}(x: u32) -> u32 {{\n"),
                2 => "    let y = x * 2; // twice\n".to_string(),
                3 => "    if y > 10 { return y; }\n".to_string(),
                4 => "    y + 1\n".to_string(),
                _ => "}\n".to_string(),
            })
            .collect();
        std::fs::write(f.root.join("code.rs"), code).unwrap();
        let mut h = f.harness(|s| { set(s); s.ide_mode = true; s.editor_word_wrap = true; s.editor_minimap = true; s.editor_show_whitespace = false; }, vec![]);
        open(&mut h, Tab::editor("code.rs", None, true));
        quiet(&mut h);
        for (_, t) in h.state_mut().repos[0].dock.iter_all_tabs_mut() {
            if let Tab::Editor(e) = t
                && let Some(ed) = e.editor_mut()
            {
                ed.toggle_fold(7);
                ed.go_to_line(2);
            }
        }
        quiet(&mut h);
        out.save(&mut h, "editor-wrap-minimap-fold");
        std::fs::remove_file(f.root.join("code.rs")).unwrap();
    }
    if wanted("rowrail") {
        // The buttons a changed file shows under the pointer, in the tree.
        std::fs::write(f.root.join("src/lib.rs"), "fn main() {}\n").unwrap();
        std::fs::write(f.root.join("src/new.rs"), "// new\n").unwrap();
        let mut h = f.harness(|s| { set(s); s.changes_tree = true; }, vec![]);
        open(&mut h, Tab::changes());
        quiet(&mut h);
        let row = h.get_all_by_label("src/lib.rs").max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).unwrap().rect().center();
        h.event(egui::Event::PointerMoved(row));
        h.step();
        h.step();
        out.save(&mut h, "changes-row-buttons");
        run(&f.git, &f.root, &["checkout", "--", "src/lib.rs"]);
        std::fs::remove_file(f.root.join("src/new.rs")).unwrap();
    }
    if wanted("groups") {
        // Changed files grouped by kind: as a list, as trees, the button's menu, and a commit's.
        let files = ["src/app.rs", "src/views/graph.rs", "src/views/panel.rs", "Cargo.toml", "site/index.html", "site/css/site.css", "site/js/menu.ts", "native/shim.c", "native/shim.h", "docs/guide.md", "README.md", ".github/workflows/ci.yml", "tools/release.ps1", "assets/logo.svg", "settings.json", "NOTES"];
        for path in files {
            std::fs::create_dir_all(f.root.join(path).parent().unwrap()).unwrap();
            std::fs::write(f.root.join(path), format!("// {path}\nline two\n")).unwrap();
        }
        run(&f.git, &f.root, &["add", "src/app.rs", "Cargo.toml", "site/index.html", "docs/guide.md"]);
        let mut h = f.harness(|s| { set(s); s.files_grouped = true; }, vec![]);
        open(&mut h, Tab::Changes(Box::new(gitem::views::changes::ChangesView::showing("src/views/graph.rs"))));
        quiet(&mut h);
        out.save(&mut h, "groups-changes");
        click(&mut h, gitem::filegroups::BUTTON);
        quiet(&mut h);
        out.save(&mut h, "groups-menu");
        click(&mut h, "Most files first");
        h.key_press(egui::Key::Escape);
        quiet(&mut h);
        click(&mut h, "Show as tree");
        quiet(&mut h);
        out.save(&mut h, "groups-changes-tree");
        drop(h);
        run(&f.git, &f.root, &["add", "-A"]);
        run(&f.git, &f.root, &["commit", "-q", "-m", "Work of many kinds"]);
        for below in [false, true] {
            let mut h = f.harness(move |s: &mut Settings| { s.theme = theme; s.files_grouped = true; s.details_below = below; }, vec![]);
            settle_a_moment(&mut h);
            click(&mut h, "Work of many kinds");
            quiet(&mut h);
            settle_a_moment(&mut h);
            out.save(&mut h, if below { "groups-details-below" } else { "groups-details" });
            if !below {
                click(&mut h, "Open all");
                quiet(&mut h);
                settle_a_moment(&mut h);
                out.save(&mut h, "groups-diff");
            }
        }
        run(&f.git, &f.root, &["reset", "-q", "--hard", "HEAD~1"]);
    }
    if wanted("fileview") {
        // Edit first in the toolbar, and the rail's Editor not lit with IDE mode off.
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::file("src/lib.rs", None, None));
        quiet(&mut h);
        out.save(&mut h, "fileview-edit");
    }
    if wanted("wrap") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::diff(DiffSource::Unstaged, Some("a.txt".into())));
        click(&mut h, "Wrap");
        quiet(&mut h);
        out.save(&mut h, "wrap-split");
        click(&mut h, "Unified");
        quiet(&mut h);
        out.save(&mut h, "wrap-unified");
    }
    if wanted("mergewide") {
        // A conflict whose lines are wider than their panes.
        let m = Fx::new();
        let long = |who: &str| format!("fn {who}() {{ let value = compute_something_rather_long(alpha, beta, gamma, delta, epsilon, zeta, eta, theta, iota, kappa, lambda); println!(\"{{value}}\"); }} // {who} END\n");
        std::fs::write(m.root.join("c.rs"), "base\n").unwrap();
        run(&m.git, &m.root, &["add", "."]);
        run(&m.git, &m.root, &["commit", "-q", "-m", "base"]);
        run(&m.git, &m.root, &["switch", "-q", "-c", "other"]);
        std::fs::write(m.root.join("c.rs"), long("theirs")).unwrap();
        run(&m.git, &m.root, &["commit", "-q", "-am", "theirs"]);
        run(&m.git, &m.root, &["switch", "-q", "-"]);
        std::fs::write(m.root.join("c.rs"), long("ours")).unwrap();
        run(&m.git, &m.root, &["commit", "-q", "-am", "ours"]);
        let _ = m.git.run_raw(Some(&m.root), &["merge", "other"]);
        let mut h = m.harness(set, vec![]);
        open(&mut h, Tab::merge("c.rs"));
        wait_for(&mut h, "Take ours");
        quiet(&mut h);
        out.save(&mut h, "merge-wide");
    }
    if wanted("overflow") {
        let extras: Vec<PathBuf> = (0..12)
            .map(|i| {
                let p = f.top.join(format!("a-repository-with-a-long-name-{i:02}"));
                if !p.exists() {
                    make_repo(&f.git, &p);
                }
                p
            })
            .collect();
        let mut h = f.harness(set, extras);
        quiet(&mut h);
        out.save(&mut h, "tabs");
        let hidden: Vec<String> = h.query_all_by_label_contains(gitem::chrome::icon::DOTS_THREE).map(|n| format!("{n:?}")).collect();
        eprintln!("overflow candidates: {}", hidden.len());
        h.query_all_by_label_contains(gitem::chrome::icon::DOTS_THREE).next().expect("the overflow button").click();
        h.step();
        h.step();
        settle_a_moment(&mut h);
        out.save(&mut h, "overflow");
    }
    if wanted("refs") {
        for i in 0..30 {
            let name = format!("ref{i:02}");
            if f.git.run(Some(&f.root), &["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")]).is_err() {
                run(&f.git, &f.root, &["branch", &name]);
            }
        }
        let mut h = f.harness(set, vec![]);
        h.set_size(vec2(1000.0, 500.0));
        open(&mut h, Tab::graph());
        h.query_all_by_label("Change a.txt, step 5").next().unwrap().click_secondary();
        settle_a_moment(&mut h);
        out.save(&mut h, "refs-menu");
        h.query_by_label_contains("refs here").unwrap().click();
        settle_a_moment(&mut h);
        out.save(&mut h, "refs-list");
    }
    if wanted("graphsearch") {
        // Two commits searched for by hash: both tinted, the one Next is on stronger and outlined.
        let sha = |rev: &str| run(&f.git, &f.root, &["rev-parse", rev]).trim().to_string();
        let query = format!("{} {}", &sha("HEAD~1")[..7], &sha("HEAD~3")[..7]);
        let mut h = f.harness(set, vec![]);
        h.set_size(vec2(1000.0, 500.0));
        open(&mut h, Tab::graph());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
        h.step();
        h.step();
        h.event(egui::Event::Text(query));
        h.step();
        h.key_press(egui::Key::Enter);
        wait_for(&mut h, "1 of 2");
        settle_a_moment(&mut h);
        out.save(&mut h, "graph-search-first");
        h.query_by_label("Next match").unwrap().click();
        settle_a_moment(&mut h);
        out.save(&mut h, "graph-search-next");
    }
    if wanted("stale") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::graph());
        let head = f.root.join(".git/HEAD");
        let was = std::fs::read(&head).unwrap();
        std::fs::write(&head, "this is not a ref
").unwrap();
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::Refresh);
        quiet(&mut h);
        settle_a_moment(&mut h);
        out.save(&mut h, "stale");
        std::fs::write(&head, was).unwrap();
    }
    if wanted("treemap") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::Treemap(Box::default()));
        out.save(&mut h, "treemap");
    }
    if wanted("visual") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::visual("a.txt"));
        out.save(&mut h, "visual");
    }
    if wanted("launchpad") {
        let base = fake_host();
        let root = f.root.clone();
        run(&f.git, &root, &["remote", "add", "origin", &format!("{base}/o/r.git")]);
        let custom = CustomHost { host: "127.0.0.1".into(), kind: ForgeKind::Gitea, api_base: String::new(), templates: Default::default() };
        let repo = identify(&format!("{base}/o/r.git"), std::slice::from_ref(&custom)).unwrap();
        gitem_core::cred::set_forge_token(&repo.token_host(), "", "FAKE_SECRET_VALUE").unwrap();
        let c2 = custom.clone();
        let mut h = f.harness(
            move |s| {
                s.theme = theme;
                s.custom_hosts = vec![c2];
            },
            vec![],
        );
        open(&mut h, Tab::Launchpad(Box::default()));
        quiet(&mut h);
        click(&mut h, "Other open (3)");
        wait_for(&mut h, "Teach the parser");
        quiet(&mut h);
        out.save(&mut h, "launchpad");
    }
    if wanted("pr") || wanted("prfiles") || wanted("prchecks") || wanted("prtalk") || wanted("prthread") || wanted("everywhere") || wanted("hosts") || wanted("fork") || wanted("hosting") {
        let base = fake_host();
        let root = f.root.clone();
        let _ = f.git.run(Some(&root), &["remote", "remove", "origin"]);
        run(&f.git, &root, &["remote", "add", "origin", &format!("{base}/o/r.git")]);
        let custom = CustomHost { host: "127.0.0.1".into(), kind: ForgeKind::Gitea, api_base: String::new(), templates: Default::default() };
        let repo = identify(&format!("{base}/o/r.git"), std::slice::from_ref(&custom)).unwrap();
        gitem_core::cred::set_forge_token(&repo.token_host(), "", "FAKE_SECRET_VALUE").unwrap();
        let settings_with = |c: CustomHost| {
            move |s: &mut Settings| {
                s.theme = theme;
                s.custom_hosts = vec![c];
                s.recent_repos = vec!["C:/work/other".to_string()];
                s.ca_file = "C:/not/a/real/ca.pem".to_string();
            }
        };
        let pr = gitem_core::forge::PullRequest { number: 7, title: "Teach the parser about wide characters".into(), author: "someone-else".into(), head: "topic".into(), base: "main".into(), url: "http://127.0.0.1:9/pulls/7".into(), body: "East Asian text was measured a column short, so rows clipped.\n\nThis gives the parser a width table, and tests it against what egui lays out.".into(), ..Default::default() };
        let mut h = f.harness(settings_with(custom.clone()), vec![]);
        h.state_mut().repos[0].open_tab(Tab::PullRequest(Box::new(gitem::views::pullrequest::PullRequestView::new(pr.clone(), "me"))));
        wait_for(&mut h, "Files (2)");
        quiet(&mut h);
        if wanted("pr") {
            out.save(&mut h, "pr");
        }
        if wanted("prfiles") {
            click(&mut h, "Files (2)");
            quiet(&mut h);
            click(&mut h, "   11");
            quiet(&mut h);
            out.save(&mut h, "prfiles");
        }
        if wanted("prchecks") {
            click(&mut h, "Checks (3)");
            quiet(&mut h);
            out.save(&mut h, "prchecks");
        }
        if wanted("prtalk") {
            click(&mut h, "Conversation (3)");
            quiet(&mut h);
            out.save(&mut h, "prtalk");
        }
        if wanted("prthread") {
            let github = CustomHost { host: "127.0.0.1".into(), kind: ForgeKind::GitHub, api_base: String::new(), templates: Default::default() };
            let mut h = f.harness(settings_with(github), vec![]);
            h.state_mut().repos[0].open_tab(Tab::PullRequest(Box::new(gitem::views::pullrequest::PullRequestView::new(pr.clone(), "me"))));
            wait_for(&mut h, "Conversation (5)");
            click(&mut h, "Conversation (5)");
            wait_for(&mut h, "Reply to cy's thread");
            quiet(&mut h);
            out.save(&mut h, "prthread");
            click(&mut h, "Reply to bea");
            wait_for(&mut h, "Post reply");
            settle_a_moment(&mut h);
            out.save(&mut h, "prreply");
        }
        if wanted("everywhere") {
            open(&mut h, Tab::Launchpad(Box::default()));
            click(&mut h, "Everything I'm in");
            wait_for(&mut h, "o/other");
            quiet(&mut h);
            out.save(&mut h, "everywhere");
        }
        if wanted("hosts") {
            // A second host that answers, one that can't be reached, and one with nothing saved.
            let lab = fake_host();
            let (dead, unsaved) = ("http://127.0.0.1:9", fake_host());
            let customs: Vec<CustomHost> = [(lab.as_str(), ForgeKind::GitLab), (dead, ForgeKind::Gitea), (unsaved.as_str(), ForgeKind::Gitea)].iter().map(|(b, kind)| CustomHost { host: b.trim_start_matches("http://").to_string(), kind: *kind, api_base: String::new(), templates: Default::default() }).collect();
            let mut recent = Vec::new();
            for (i, (b, c)) in [lab.as_str(), dead, unsaved.as_str()].iter().zip(&customs).enumerate() {
                let dir = f.top.join(format!("recent{i}"));
                make_repo(&f.git, &dir);
                run(&f.git, &dir, &["remote", "add", "origin", &format!("{b}/team/app.git")]);
                recent.push(gitem_core::Repo::open(f.git.clone(), &dir).unwrap().root.to_string_lossy().replace('\\', "/"));
                if i < 2 {
                    let id = identify(&format!("{b}/team/app.git"), std::slice::from_ref(c)).unwrap();
                    gitem_core::cred::set_forge_token(&id.token_host(), "", "FAKE_SECRET_VALUE").unwrap();
                }
            }
            let mut all = customs.clone();
            all.push(custom.clone());
            let mut h = f.harness(
                move |s: &mut Settings| {
                    s.theme = theme;
                    s.custom_hosts = all;
                    s.recent_repos = recent;
                },
                vec![],
            );
            open(&mut h, Tab::Launchpad(Box::default()));
            click(&mut h, "Everything I'm in");
            wait_for(&mut h, "o/other");
            wait_for(&mut h, "team/app");
            quiet(&mut h);
            out.save(&mut h, "hosts");
        }
        if wanted("fork") {
            let fork = gitem_core::forge::PullRequest { from_fork: true, head_repo: "them/r".into(), head: "from-a-fork".into(), ..pr.clone() };
            let (remotes, ctx) = (h.state().repos[0].data.remotes().to_vec(), h.ctx.clone());
            let form = gitem::views::launchpad::push_to_fork_form(&fork, "pr/7", Some(&repo), &remotes);
            h.state_mut().apply_action(&ctx, gitem::action::Action::Form(form));
            settle_a_moment(&mut h);
            out.save(&mut h, "fork");
            h.state_mut().apply_action(&ctx, gitem::action::Action::Refresh);
        }
        if wanted("hosting") {
            let mut h = f.harness(settings_with(custom), vec![]);
            open(&mut h, Tab::Settings(Box::new(gitem::views::settings::SettingsView::on_page("hosting"))));
            settle_a_moment(&mut h);
            out.save(&mut h, "hosting");
        }
    }
    if wanted("prune") {
        for b in ["finished-one", "finished-two"] {
            let _ = f.git.run(Some(&f.root), &["branch", b]);
        }
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::Prune(Box::default()));
        settle_a_moment(&mut h);
        out.save(&mut h, "prune");
    }
    if wanted("undo") {
        let _ = f.git.run(Some(&f.root), &["branch", "going"]);
        let mut h = f.harness(set, vec![]);
        h.state_mut().repos[0].queue_for_test(gitem_core::ops::branch_delete("going", true));
        wait_for(&mut h, "Undo delete of branch going");
        quiet(&mut h);
        out.save(&mut h, "undo");
        h.get_by_label("Undo delete of branch going").hover();
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(900) {
            h.step();
            std::thread::sleep(Duration::from_millis(20));
        }
        out.save(&mut h, "tooltip");
    }
    if wanted("console") {
        // Cards for what ran, a failure, a long output folded, and a command too long for the status bar.
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::Console(Box::default()));
        quiet(&mut h);
        {
            use gitem_core::runner::LogEntry;
            let root = h.state().repos[0].repo.root.display().to_string();
            let mut log = h.state().repos[0].repo.git.log.lock().unwrap();
            log.clear();
            let e = |command: &str, code: i32, millis: u128, output: &str| LogEntry { command: command.into(), cwd: root.clone(), code, millis, output: output.into(), is_write: true };
            log.push_back(e("git fetch --prune origin", 0, 1830, &gitem_core::runner::squash_progress("remote: Counting objects:   1% (2/177)   \rremote: Counting objects: 100% (177/177), done.\nReceiving objects:  50% (89/177)\rReceiving objects: 100% (177/177), 3.10 MiB | 2.00 MiB/s, done.\nFrom https://example.invalid/r\n   1a2b3c4..5d6e7f8  main       -> origin/main\n")));
            log.push_back(e("git switch feature/parser", 1, 42, "error: Your local changes to the following files would be overwritten by checkout:\n\tsrc/lib.rs\nPlease commit your changes or stash them before you switch branches.\nAborting\n"));
            let long: Vec<String> = (1..=30).map(|i| format!("a{i:02}f3c1 Change number {i}")).collect();
            log.push_back(e("git log --oneline -30", 0, 12, &(long.join("\n") + "\n")));
            log.push_back(e("git commit -F - --cleanup=strip --author \"Someone Somewhere <someone@example.invalid>\" -- src/lib.rs src/parser/mod.rs src/parser/tokens.rs src/parser/expressions.rs README.md", 0, 230, "[main 9f8e7d6] Tidy the parser\n 5 files changed, 42 insertions(+), 17 deletions(-)\n"));
        }
        quiet(&mut h);
        h.set_size(vec2(900.0, 900.0));
        quiet(&mut h);
        out.save(&mut h, "console");
    }
    if wanted("grep") {
        let mut h = f.harness(set, vec![]);
        h.state_mut().repos[0].open_tab(Tab::Grep(Box::new(gitem::views::find::FindView::looking_for("println", None))));
        quiet(&mut h);
        wait_for(&mut h, "src/lib.rs");
        quiet(&mut h);
        out.save(&mut h, "grep");
    }
    if wanted("find") {
        // Find in files in the sidebar, beside an editor, with a change and a new file among
        // what's found.
        let src = |name: &str, body: &str| {
            std::fs::create_dir_all(f.root.join("src/render")).unwrap();
            std::fs::write(f.root.join(name), body).unwrap();
        };
        src("src/render/frame.rs", "use crate::render::Surface;\n\n/// One frame, drawn to a surface.\npub fn draw_frame(surface: &mut Surface, scene: &Scene) {\n    surface.clear();\n    for layer in &scene.layers {\n        draw_layer(surface, layer);\n    }\n    surface.present();\n}\n");
        src("src/render/layer.rs", "pub fn draw_layer(surface: &mut Surface, layer: &Layer) {\n    if layer.hidden {\n        return;\n    }\n    for sprite in &layer.sprites {\n        surface.draw_sprite(sprite);\n    }\n}\n");
        run(&f.git, &f.root, &["add", "src/render"]);
        run(&f.git, &f.root, &["commit", "-q", "-m", "render"]);
        src("src/render/frame.rs", "use crate::render::Surface;\n\n/// One frame, drawn to a surface, then shown.\npub fn draw_frame(surface: &mut Surface, scene: &Scene) {\n    surface.clear();\n    for layer in scene.layers.iter().filter(|l| l.visible) {\n        draw_layer(surface, layer);\n    }\n    surface.present();\n}\n");
        src("src/render/debug.rs", "/// Draws the outline of every sprite, to see where they are.\npub fn draw_outlines(surface: &mut Surface, layer: &Layer) {\n    for sprite in &layer.sprites {\n        surface.draw_rect(sprite.bounds(), DEBUG_COLOR);\n    }\n}\n");
        let mut h = f.harness(move |s| {
            set(s);
            s.ide_mode = true;
        }, vec![]);
        quiet(&mut h);
        h.state_mut().repos[0].open_tab(Tab::editor("src/render/frame.rs", Some(5), true));
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::FindInFiles { text: Some("draw_".into()), folder: None });
        wait_for(&mut h, "src/render/layer.rs");
        quiet(&mut h);
        h.get_by_label("4: pub fn draw_frame(surface: &mut Surface, scene: &Scene) {").click();
        quiet(&mut h);
        out.save(&mut h, "find");
    }
    if wanted("keysbelow") {
        let mut h = f.harness(move |s| {
            s.theme = theme;
            s.key_bindings.insert("fetch".to_string(), "Ctrl+Shift+L".to_string());
        }, vec![]);
        open(&mut h, Tab::Settings(Box::new(gitem::views::settings::SettingsView::on_page("workflow"))));
        settle_a_moment(&mut h);
        h.set_size(vec2(1280.0, 2400.0));
        settle_a_moment(&mut h);
        out.save(&mut h, "keysbelow");
    }
    if wanted("helpkeys") {
        let mut h = f.harness(move |s| {
            s.theme = theme;
            s.key_bindings.insert("fetch".to_string(), "Ctrl+Shift+L".to_string());
        }, vec![]);
        h.key_press(egui::Key::F1);
        settle_a_moment(&mut h);
        out.save(&mut h, "helpkeys");
    }
    if wanted("across") {
        let other = f.top.join("other-repo");
        make_repo(&f.git, &other);
        std::fs::write(other.join("new.txt"), "n\n").unwrap();
        let mut h = f.harness(set, vec![other]);
        wait_for(&mut h, " open");
        quiet(&mut h);
        out.save(&mut h, "across");
        let summary = h.query_all_by_label_contains(" open").next().unwrap().accesskit_node().label().unwrap().to_string();
        click(&mut h, &summary);
        settle_a_moment(&mut h);
        out.save(&mut h, "acrossopen");
    }
    if wanted("restored") {
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::from_spec("search:change:parser after:2024-01-01").unwrap());
        settle_a_moment(&mut h);
        out.save(&mut h, "restored");
    }
    if wanted("keys") {
        let mut h = f.harness(move |s| {
            s.theme = theme;
            s.key_bindings.insert("fetch".to_string(), "Ctrl+Shift+L".to_string());
        }, vec![]);
        open(&mut h, Tab::Settings(Box::new(gitem::views::settings::SettingsView::on_page("workflow"))));
        settle_a_moment(&mut h);
        out.save(&mut h, "keys");
    }
    if wanted("drop") {
        let mut h = f.harness(set, vec![]);
        h.input_mut().hovered_files.push(egui::HoveredFile { path: Some(f.root.clone()), mime: String::new() });
        settle_a_moment(&mut h);
        out.save(&mut h, "drop");
    }
    if wanted("toasts") {
        let mut h = f.harness(set, vec![]);
        let ctx = h.ctx.clone();
        use gitem::action::Action;
        for t in [Action::note("No layouts are saved."), Action::done("Committed 3f2a91c \"Tidy the parser\" on main"), Action::warn("That needs a repository. Open or clone one first, then try again from the palette.")] {
            h.state_mut().apply_action(&ctx, t);
        }
        settle_a_moment(&mut h);
        out.save(&mut h, "toasts");
    }
    if wanted("credentials") {
        gitem_core::cred::set_forge_token("git.example.invalid", "someone", "FAKE_SECRET_VALUE").unwrap();
        gitem_core::cred::set_ai_key("anthropic", "FAKE_SECRET_VALUE").unwrap();
        gitem_core::cred::store(&format!("{}https://code.example.invalid", gitem_core::cred::PREFIX_GIT), "another.person", "FAKE_SECRET_VALUE").unwrap();
        let mut h = f.harness(set, vec![]);
        open(&mut h, Tab::Credentials(Box::default()));
        wait_for(&mut h, "Stored secrets");
        quiet(&mut h);
        out.save(&mut h, "credentials");
    }
}

/// Draws each scene in Dark and in Light, or in the themes SCREENS_THEMES names.
#[test]
#[ignore = "writes pictures for someone to look at: set SCREENS_OUT"]
fn draw_screens() {
    let dir = PathBuf::from(std::env::var("SCREENS_OUT").expect("SCREENS_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    // Other themes, by name: SCREENS_THEMES=Paper,Forest draws those in place of the two.
    if let Ok(names) = std::env::var("SCREENS_THEMES") {
        for name in names.split(',') {
            let theme = ThemeChoice::ALL.into_iter().find(|t| t.name() == name).expect("SCREENS_THEMES names themes");
            scene_set(&Out { dir: dir.clone(), theme: Box::leak(name.to_lowercase().into_boxed_str()) }, theme);
        }
        return;
    }
    scene_set(&Out { dir: dir.clone(), theme: "dark" }, ThemeChoice::Dark);
    scene_set(&Out { dir, theme: "light" }, ThemeChoice::Light);
}

// ---- pictures for the project's website ---------------------------------------------------
//
// A made-up project, "starforge", with made-up people and dates, so nothing in these pictures
// comes from the machine that draws them: no paths, names or accounts. Opt-in like the rest:
//
//   SITE_SHOTS_OUT=docs/assets/screens cargo test -p gitem --test screens draw_site_screens -- --ignored

const PEOPLE: [(&str, &str); 4] = [("Mara Voss", "mara@example.com"), ("Jin Park", "jin@example.com"), ("Theo Okafor", "theo@example.com"), ("Lena Fischer", "lena@example.com")];

struct Demo {
    git: GitExe,
    root: PathBuf,
    /// Seconds before now of the next commit, counting down.
    ago: std::cell::Cell<i64>,
}

impl Demo {
    fn git(&self, who: usize, args: &[&str]) -> String {
        let (name, email) = PEOPLE[who];
        let when = format!("{} +0000", chrono_now() - self.ago.get());
        let out = std::process::Command::new(&self.git.path)
            .current_dir(&self.root)
            .args(args)
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", email)
            .env("GIT_COMMITTER_NAME", name)
            .env("GIT_COMMITTER_EMAIL", email)
            .env("GIT_AUTHOR_DATE", &when)
            .env("GIT_COMMITTER_DATE", &when)
            .output()
            .unwrap();
        assert!(out.status.success() || args.first() == Some(&"merge"), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
    fn write(&self, path: &str, text: &str) {
        let p = self.root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    /// A commit by `who`, `hours` after the last one.
    fn commit(&self, who: usize, hours: i64, message: &str) {
        self.ago.set(self.ago.get() - hours * 3600);
        self.git(who, &["add", "-A"]);
        self.git(who, &["commit", "-q", "-m", message]);
    }
    fn merge(&self, who: usize, hours: i64, branch: &str) {
        self.ago.set(self.ago.get() - hours * 3600);
        self.git(who, &["merge", "-q", "--no-ff", branch, "-m", &format!("Merge branch '{branch}'")]);
    }
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

const PHYSICS: &str = "//! Collision: a uniform grid for the broad phase, swept tests for anything fast.

use crate::math::{Aabb, Vec2};

/// Cells a little larger than the biggest common body.
pub const CELL: f32 = 64.0;
/// Bodies faster than this per step are swept, so they can't pass through walls.
pub const SWEEP_SPEED: f32 = 24.0;

pub struct Body {
    pub pos: Vec2,
    pub vel: Vec2,
    pub bounds: Aabb,
    pub mass: f32,
}

pub struct World {
    bodies: Vec<Body>,
    grid: Grid,
}

impl World {
    pub fn step(&mut self, dt: f32) {
        for body in &mut self.bodies {
            body.vel.y -= 9.81 * dt;
            body.pos += body.vel * dt;
        }
        self.grid.rebuild(&self.bodies);
        for (a, b) in self.grid.pairs() {
            resolve(&mut self.bodies, a, b);
        }
    }
}

fn resolve(bodies: &mut [Body], a: usize, b: usize) {
    let overlap = bodies[a].bounds.overlap(&bodies[b].bounds);
    if overlap.length() == 0.0 {
        return;
    }
    let total = bodies[a].mass + bodies[b].mass;
    let push = overlap * (bodies[b].mass / total);
    bodies[a].pos -= push;
    bodies[b].pos += overlap - push;
}
";

fn build_demo(git: &GitExe, root: &Path) -> Demo {
    std::fs::create_dir_all(root).unwrap();
    // The hours between the commits below add up to 249: the newest is a few hours old.
    let d = Demo { git: git.clone(), root: root.to_path_buf(), ago: std::cell::Cell::new((249 + 3) * 3600) };
    d.git(0, &["init", "-q", "-b", "main"]);
    d.git(0, &["config", "core.autocrlf", "false"]);
    d.write("Cargo.toml", "[package]\nname = \"starforge\"\nversion = \"0.1.0\"\nedition = \"2024\"\n");
    d.write("README.md", "# starforge\n\nA small, loud 2D game engine.\n");
    d.write("src/main.rs", "mod game_loop;\nmod math;\nmod physics;\nmod render;\n\nfn main() {\n    game_loop::run(60);\n}\n");
    d.write("src/math.rs", "pub use glam::Vec2;\n\npub struct Aabb {\n    pub min: Vec2,\n    pub max: Vec2,\n}\n");
    d.commit(0, 0, "Initial engine skeleton");
    d.write("src/game_loop.rs", "/// A fixed-step loop: physics at a steady rate, drawing as fast as the screen allows.\npub fn run(hz: u32) {\n    let step = 1.0 / hz as f32;\n    let mut acc = 0.0;\n    loop {\n        acc += frame_time();\n        while acc >= step {\n            update(step);\n            acc -= step;\n        }\n        draw(acc / step);\n    }\n}\n");
    d.commit(0, 20, "Add a fixed-step game loop");
    d.write("src/render.rs", "/// Sprites are drawn in batches, one per texture, sorted by layer.\npub struct Batch {\n    pub texture: u32,\n    pub quads: Vec<Quad>,\n}\n\npub fn draw(batches: &mut [Batch]) {\n    batches.sort_by_key(|b| b.texture);\n    for b in batches.iter() {\n        submit(b);\n    }\n}\n");
    d.commit(1, 26, "Renderer: batch sprites by texture");
    d.write("src/physics.rs", &PHYSICS.replace("/// Bodies faster than this per step are swept, so they can't pass through walls.\npub const SWEEP_SPEED: f32 = 24.0;\n", ""));
    d.commit(2, 30, "Physics: broad phase with a uniform grid");
    d.git(0, &["tag", "v0.1.0"]);

    d.git(3, &["switch", "-q", "-c", "feature/particles"]);
    d.write("src/particles.rs", "pub struct Emitter {\n    pub rate: f32,\n    pub life: f32,\n    pool: Vec<Particle>,\n}\n");
    d.commit(3, 18, "Particles: emitter and pool");
    d.write("src/particles.rs", "pub struct Emitter {\n    pub rate: f32,\n    pub life: f32,\n    pub spin: f32,\n    pool: Vec<Particle>,\n}\n\nimpl Emitter {\n    /// Fades and spins each particle over its lifetime.\n    pub fn update(&mut self, dt: f32) {\n        for p in &mut self.pool {\n            p.age += dt;\n            p.alpha = 1.0 - p.age / self.life;\n            p.angle += self.spin * dt;\n        }\n    }\n}\n");
    d.commit(3, 9, "Particles: fade and spin over their lifetime");
    d.git(0, &["switch", "-q", "main"]);
    d.write("src/physics.rs", PHYSICS);
    d.commit(2, 5, "Fix tunnelling at high speed");
    d.merge(0, 14, "feature/particles");
    d.write("src/audio.rs", "/// Music streams from disk; switching tracks crossfades over `fade` seconds.\npub struct Music {\n    pub fade: f32,\n}\n");
    d.commit(1, 22, "Audio: streaming music with crossfade");
    d.write("Cargo.toml", "[package]\nname = \"starforge\"\nversion = \"0.9.0\"\nedition = \"2024\"\n");
    d.commit(0, 6, "Bump version to 0.9.0");
    d.git(0, &["tag", "v0.9.0"]);

    d.git(3, &["switch", "-q", "-c", "fix/stick-deadzone"]);
    d.write("src/input.rs", "/// A radial deadzone: small stick movements are ignored in every direction alike.\npub fn deadzone(x: f32, y: f32, r: f32) -> (f32, f32) {\n    let len = (x * x + y * y).sqrt();\n    if len < r { (0.0, 0.0) } else { (x, y) }\n}\n");
    d.commit(3, 11, "Input: radial deadzone for analog sticks");
    d.git(0, &["switch", "-q", "main"]);
    d.write("src/render.rs", "/// Sprites are drawn in batches, one per texture, sorted by layer.\npub struct Batch {\n    pub texture: u32,\n    pub quads: Vec<Quad>,\n}\n\npub fn draw(batches: &mut [Batch]) {\n    batches.sort_by_key(|b| b.texture);\n    for b in batches.iter() {\n        submit(b);\n    }\n    bloom::apply(0.8);\n}\n");
    d.commit(1, 16, "Renderer: HDR bloom pass");
    d.write("README.md", "# starforge\n\nA small, loud 2D game engine.\n\n## Building on Linux\n\nInstall the ALSA and Vulkan headers, then `cargo run --release`.\n");
    d.commit(3, 4, "Docs: building on Linux");
    d.merge(0, 20, "fix/stick-deadzone");
    d.write("Cargo.toml", "[package]\nname = \"starforge\"\nversion = \"1.0.0\"\nedition = \"2024\"\n");
    d.commit(0, 8, "Release 1.0");
    d.git(0, &["tag", "-a", "v1.0.0", "-m", "starforge 1.0"]);
    let released = d.git(0, &["rev-parse", "HEAD"]);
    d.write("src/weapons.rs", "/// Rockets are swept bodies: fast enough to need it.\npub struct Rocket {\n    pub speed: f32,\n    pub blast: f32,\n}\n");
    d.commit(2, 30, "Physics: continuous collision for projectiles");

    d.git(1, &["switch", "-q", "-c", "feature/shaders"]);
    d.write("src/shaders.rs", "/// Shaders reload from disk when they change, and report compile errors in the game.\npub fn watch(dir: &str) {}\n");
    d.commit(1, 7, "Shaders: hot reload from disk");
    d.write("src/shaders.rs", "/// Shaders reload from disk when they change, and report compile errors in the game.\npub fn watch(dir: &str) {\n    for change in notify(dir) {\n        if let Err(e) = compile(&change) {\n            overlay::error(&e);\n        }\n    }\n}\n");
    d.commit(1, 3, "Shaders: show compile errors in-game");
    d.git(0, &["switch", "-q", "main"]);
    // Where a teammate's clone would be: one commit behind. Never fetched.
    d.git(0, &["remote", "add", "origin", "https://example.com/starforge/engine.git"]);
    d.git(0, &["update-ref", "refs/remotes/origin/main", &released]);
    d.git(0, &["branch", "-q", "--set-upstream-to=origin/main", "main"]);
    d
}

/// A folder with a repository in each state the Folders page tells apart.
fn folder_of_repos(git: &GitExe, beside: &Path) -> String {
    let top = beside.join("projects");
    let shown = top.to_string_lossy().replace('\\', "/");
    // Made for the theme before this one.
    if top.exists() {
        return shown;
    }
    std::fs::create_dir_all(top.join("tools")).unwrap();
    let run = |at: &Path, args: &[&str]| {
        git.run(Some(at), args).unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    };
    let commit = |at: &Path, n: &str| {
        std::fs::write(at.join("a.txt"), n).unwrap();
        run(at, &["add", "-A"]);
        run(at, &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "-m", &format!("Change {n}")]);
    };
    run(beside, &["init", "-q", "--bare", "-b", "main", "projects.git"]);
    for (i, name) in ["api", "tools/lint", "web", "notes"].into_iter().enumerate() {
        let r = top.join(name);
        std::fs::create_dir_all(&r).unwrap();
        run(&r, &["init", "-q", "-b", "main"]);
        commit(&r, "one");
        if i < 3 {
            let url = if name.contains('/') { "../../../projects.git" } else { "../../projects.git" };
            run(&r, &["remote", "add", "origin", url]);
            run(&r, &["push", "-q", "-u", "origin", &format!("main:refs/heads/{}", name.replace('/', "-"))]);
        }
        match i {
            0 => commit(&r, "two"),
            1 => {
                commit(&r, "two");
                run(&r, &["push", "-q", "origin", "main:refs/heads/tools-lint"]);
                run(&r, &["reset", "-q", "--hard", "HEAD~1"]);
            }
            2 => {
                run(&r, &["branch", "feature/login"]);
                std::fs::write(r.join("a.txt"), "edited").unwrap();
                std::fs::write(r.join("new.txt"), "new").unwrap();
            }
            _ => run(&r, &["switch", "-q", "--detach"]),
        }
    }
    shown
}

fn site_harness(git: &GitExe, root: &Path, tweak: impl FnOnce(&mut Settings)) -> Harness<'static, GitemApp> {
    let mut settings = Settings { details_on_open: true, theme: ThemeChoice::Black, accent: "Amber".into(), ..Default::default() };
    // To see the pictures in another theme, with its own accent: SITE_SHOTS_THEME=Light.
    if let Ok(name) = std::env::var("SITE_SHOTS_THEME") {
        settings.theme = ThemeChoice::ALL.into_iter().find(|t| t.name() == name).expect("SITE_SHOTS_THEME names a theme");
        settings.accent.clear();
    }
    tweak(&mut settings);
    let ctx = egui::Context::default();
    let mut app = GitemApp::with_settings(&ctx, settings);
    app.git = Ok(git.clone());
    let root = root.to_path_buf();
    let mut opened = false;
    let builder: HarnessBuilder<GitemApp> = Harness::builder().allow_missing_glyphs().with_size(vec2(1440.0, 900.0)).with_max_steps(5);
    let mut h = builder.build_ui_state(
        move |ui, app: &mut GitemApp| {
            if !opened {
                opened = true;
                let c = ui.ctx().clone();
                gitem::theme::install_fonts(&c);
                app.open_repo(&c, &root, false);
            }
            app.frame(ui);
        },
        app,
    );
    let t = Instant::now();
    while !h.state().repos.first().is_some_and(|r| r.data.status.get().is_some() && r.data.refs.get().is_some()) {
        h.step();
        assert!(t.elapsed() < PATIENCE, "the repository never loaded");
        std::thread::sleep(Duration::from_millis(10));
    }
    quiet(&mut h);
    settle_a_moment(&mut h);
    quiet(&mut h);
    h
}

fn site_save(h: &mut Harness<GitemApp>, dir: &Path, name: &str) {
    h.step();
    let img = h.render().expect("wgpu render");
    let path = dir.join(format!("{name}.png"));
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

fn hover_row(h: &mut Harness<GitemApp>, label: &str) {
    let at = h.get_all_by_label(label).max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).unwrap().rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.step();
}

#[test]
#[ignore = "writes the website's pictures: set SITE_SHOTS_OUT"]
fn draw_site_screens() {
    let dir = PathBuf::from(std::env::var("SITE_SHOTS_OUT").expect("SITE_SHOTS_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    let git = GitExe::discover(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let top = tmp.path().canonicalize().unwrap();

    // The graph, with the newest commit's details.
    let root = top.join("starforge");
    let d = build_demo(&git, &root);
    {
        let mut h = site_harness(&git, &root, |_| {});
        open(&mut h, Tab::graph());
        quiet(&mut h);
        site_save(&mut h, &dir, "graph");
    }

    // Work in progress: Changes as a tree, a diff beside it, and a row's buttons under the pointer.
    d.write("src/physics.rs", &PHYSICS.replace("pub const CELL: f32 = 64.0;", "pub const CELL: f32 = 96.0;").replace("            body.vel.y -= 9.81 * dt;\n", "            body.vel.y -= GRAVITY * dt;\n            body.vel *= 1.0 - DRAG * dt;\n"));
    d.write("src/render.rs", "/// Sprites are drawn in batches, one per texture, sorted by layer.\npub struct Batch {\n    pub texture: u32,\n    pub layer: i32,\n    pub quads: Vec<Quad>,\n}\n\npub fn draw(batches: &mut [Batch]) {\n    batches.sort_by_key(|b| (b.layer, b.texture));\n    for b in batches.iter() {\n        submit(b);\n    }\n    bloom::apply(0.8);\n}\n");
    d.write("src/weapons/railgun.rs", "/// Charges for `charge` seconds, then hits everything on its line.\npub struct Railgun {\n    pub charge: f32,\n}\n");
    {
        let mut h = site_harness(&git, &root, |s| s.changes_tree = true);
        open(&mut h, Tab::changes());
        quiet(&mut h);
        let row = h.get_all_by_label("src/physics.rs").max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).unwrap();
        row.click();
        quiet(&mut h);
        settle_a_moment(&mut h);
        quiet(&mut h);
        hover_row(&mut h, "src/render.rs");
        site_save(&mut h, &dir, "changes");
    }

    // IDE mode: the editor with its change marks, the Files tree and Changes beside it.
    {
        let mut h = site_harness(&git, &root, |s| s.ide_mode = true);
        open(&mut h, Tab::editor("src/physics.rs", Some(22), true));
        let ctx = h.ctx.clone();
        h.state_mut().apply_action(&ctx, gitem::action::Action::Layout(gitem::layouts::Preset::Ide));
        quiet(&mut h);
        settle_a_moment(&mut h);
        quiet(&mut h);
        site_save(&mut h, &dir, "editor");
    }

    // A side-by-side diff.
    {
        let mut h = site_harness(&git, &root, |_| {});
        open(&mut h, Tab::diff(DiffSource::Unstaged, Some("src/physics.rs".into())));
        quiet(&mut h);
        click(&mut h, "Side by side");
        // The pointer away from the button it just pressed.
        h.event(egui::Event::PointerGone);
        quiet(&mut h);
        site_save(&mut h, &dir, "diff");
    }

    // A merge conflict, in the merge tool.
    let conflict = top.join("starforge-merge");
    let c = build_demo(&git, &conflict);
    c.git(2, &["switch", "-q", "-c", "tune/gravity"]);
    c.write("src/physics.rs", &PHYSICS.replace("            body.vel.y -= 9.81 * dt;\n", "            body.vel.y -= 12.0 * dt; // snappier jumps\n").replace("pub const CELL: f32 = 64.0;", "pub const CELL: f32 = 48.0;"));
    c.commit(2, 2, "Gravity: snappier jumps");
    c.git(0, &["switch", "-q", "main"]);
    c.write("src/physics.rs", &PHYSICS.replace("            body.vel.y -= 9.81 * dt;\n", "            body.vel.y -= self.gravity * dt;\n").replace("pub const CELL: f32 = 64.0;", "pub const CELL: f32 = 80.0;"));
    c.commit(0, 1, "Gravity per world, for low-gravity levels");
    c.git(0, &["merge", "tune/gravity"]);
    {
        let mut h = site_harness(&git, &conflict, |_| {});
        open(&mut h, Tab::merge("src/physics.rs"));
        quiet(&mut h);
        wait_for(&mut h, "Take");
        quiet(&mut h);
        site_save(&mut h, &dir, "merge");
    }
}

/// LFS is optional, even when rendering the other screenshots.
#[test]
#[ignore = "requires git-lfs and writes a screenshot to SITE_SHOTS_OUT"]
fn draw_lfs_inventory() {
    let dir = PathBuf::from(std::env::var("SITE_SHOTS_OUT").expect("SITE_SHOTS_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    let git = GitExe::discover(None).unwrap();
    if !git.run_raw(None, &["lfs", "version"]).is_ok_and(|o| o.ok()) { return; }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap().join("starforge");
    let d = build_demo(&git, &root);
    let run = |args: &[&str]| git.run(Some(&root), args).unwrap();
    run(&["lfs", "install", "--local", "--skip-repo"]);
    run(&["lfs", "track", "*.psd"]);
    let paths = ["art/sky.psd", "art/ground.psd", "art/ship.psd", "art/interface.psd"];
    for (i, path) in paths.iter().enumerate() {
        d.write(path, &"Artwork".repeat((i + 1) * 1024));
    }
    d.write("art/background.psd", &format!("version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 9876543\n", "b".repeat(64)));
    run(&["add", ".gitattributes", "art"]);
    d.commit(0, 2, "Add artwork");
    for path in [paths[1], paths[3]] {
        std::fs::write(root.join(path), run(&["show", &format!("HEAD:{path}")]).stdout).unwrap();
    }
    let mut h = site_harness(&git, &root, |_| {});
    // This scratch repository's only local programs are the LFS filters installed above.
    if h.query_by_label("Let them run").is_some() {
        settle_a_moment(&mut h);
        click(&mut h, "Let them run");
        quiet(&mut h);
    }
    open(&mut h, Tab::lfs());
    wait_for(&mut h, "5 tracked files");
    quiet(&mut h);
    assert!(h.query_by_label("Let them run").is_none());
    settle_a_moment(&mut h);
    quiet(&mut h);
    site_save(&mut h, &dir, "lfs");
}
