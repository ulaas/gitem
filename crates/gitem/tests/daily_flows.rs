//! Everyday features driven through the real UI against real git in throwaway repositories: undo,
//! branch cleanup, and what's added beside them. Clicks and keys are kittest's synthetic input.
gitem_testenv::isolate!();

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, HarnessBuilder};
use gitem::app::GitemApp;
use gitem::views::Tab;
use gitem_core::GitExe;
use gitem_core::settings::Settings;

const PATIENCE: Duration = Duration::from_secs(180);

struct Fx {
    _dir: tempfile::TempDir,
    root: PathBuf,
    git: GitExe,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("repo");
        std::fs::create_dir(&root).unwrap();
        let mut git = GitExe::discover(None).expect("git");
        git.helper = Some(PathBuf::from(env!("CARGO_BIN_EXE_gitem")));
        let f = Self { _dir: dir, root, git };
        f.git(&["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "Test User"), ("user.email", "test@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
            f.git(&["config", k, v]);
        }
        f.write("a.txt", "one\n");
        f.commit("first");
        f
    }
    fn git(&self, args: &[&str]) -> String {
        self.git.run(Some(&self.root), args).unwrap_or_else(|e| panic!("git {args:?}: {e}")).text()
    }
    fn write(&self, p: &str, s: &str) {
        let f = self.root.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, s).unwrap();
    }
    fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.root.join(p)).unwrap()
    }
    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", msg]);
    }
    /// Beside the repository, in the form git can take as an argument.
    fn beside(&self, name: &str) -> PathBuf {
        self._dir.path().join(name)
    }
    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_string()
    }
    fn harness(&self, tweak: impl FnOnce(&mut Settings)) -> Harness<'static, GitemApp> {
        let ctx = egui::Context::default();
        let mut settings = Settings { details_on_open: false, ..Default::default() };
        tweak(&mut settings);
        let mut app = GitemApp::with_settings(&ctx, settings);
        app.git = Ok(self.git.clone());
        let root = self.root.clone();
        let mut opened = false;
        let builder: HarnessBuilder<GitemApp> = Harness::builder().allow_missing_glyphs().with_size(vec2(1500.0, 940.0)).with_max_steps(5);
        let mut h = builder.build_ui_state(
            move |ui, app: &mut GitemApp| {
                if !opened {
                    opened = true;
                    let c = ui.ctx().clone();
                    app.open_repo(&c, &root, false);
                }
                app.frame(ui);
            },
            app,
        );
        settle(&mut h);
        h
    }
}

fn settle(h: &mut Harness<GitemApp>) {
    let t = Instant::now();
    let mut frames = 0;
    while frames < 5 {
        h.step();
        let loaded = h.state().repos.first().is_none_or(|r| r.data.status.get().is_some() && r.data.refs.get().is_some());
        frames = if loaded && gitem::task::running(&h.ctx) == 0 && h.state().ops_idle() { frames + 1 } else { 0 };
        assert!(t.elapsed() < PATIENCE, "background work never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(h: &mut Harness<GitemApp>, what: &str, cond: impl Fn(&Harness<GitemApp>) -> bool) {
    let t = Instant::now();
    while !cond(h) {
        h.step();
        assert!(t.elapsed() < PATIENCE, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_label(h: &mut Harness<GitemApp>, label: &str) {
    wait_for(h, label, |h| h.query_by_label(label).is_some());
}

fn wait_for_text(h: &mut Harness<GitemApp>, text: &str) {
    wait_for(h, text, |h| h.query_by_label_contains(text).is_some());
}

fn click(h: &mut Harness<GitemApp>, label: &str) {
    wait_for_label(h, label);
    // A dialog takes no clicks for a moment after it appears. A person never notices.
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(250) {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.get_by_label(label).click();
    h.step();
    h.step();
}

fn open(h: &mut Harness<GitemApp>, tab: Tab) {
    h.state_mut().repos[0].open_tab(tab);
    h.step();
    settle(h);
}

#[test]
fn a_hard_reset_is_taken_back_from_the_toolbar() {
    let f = Fx::new();
    f.write("a.txt", "two\n");
    f.commit("second");
    let tip = f.head();
    f.write("a.txt", "not committed\n");
    let mut h = f.harness(|_| {});
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::reset("HEAD~1", gitem_core::ops::ResetMode::Hard));
    settle(&mut h);
    assert_eq!(f.read("a.txt"), "one\n");
    click(&mut h, "Undo reset");
    wait_for_text(&mut h, "uncommitted changes come back");
    let t = Instant::now();
    while h.query_all_by_label("Undo reset").count() < 2 {
        h.step();
        assert!(t.elapsed() < PATIENCE);
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(250) {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.query_all_by_label("Undo reset").last().unwrap().click();
    h.step();
    settle(&mut h);
    assert_eq!(f.head(), tip);
    assert_eq!(f.read("a.txt"), "not committed\n");
    assert!(h.query_by_label("Redo reset").is_some(), "and it can be redone");
}

#[test]
fn a_new_operation_replaces_what_can_be_undone() {
    let f = Fx::new();
    f.git(&["branch", "gone"]);
    let mut h = f.harness(|s| s.confirm_destructive = false);
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::branch_delete("gone", false));
    settle(&mut h);
    wait_for_label(&mut h, "Undo delete of branch gone");
    f.write("s.txt", "s\n");
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::stage_all());
    settle(&mut h);
    assert!(h.query_by_label("Undo delete of branch gone").is_none());
}

#[test]
fn a_deleted_branch_comes_back_with_confirmations_off() {
    let f = Fx::new();
    f.git(&["branch", "gone"]);
    let tip = f.head();
    let mut h = f.harness(|s| s.confirm_destructive = false);
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::branch_delete("gone", false));
    settle(&mut h);
    click(&mut h, "Undo delete of branch gone");
    settle(&mut h);
    assert_eq!(f.git(&["rev-parse", "refs/heads/gone"]).trim(), tip);
}

#[test]
fn undo_says_why_when_it_can_no_longer_be_done() {
    let f = Fx::new();
    f.write("a.txt", "two\n");
    f.commit("second");
    let mut h = f.harness(|s| s.confirm_destructive = false);
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::reset("HEAD~1", gitem_core::ops::ResetMode::Keep));
    settle(&mut h);
    f.write("b.txt", "b\n");
    f.commit("made outside gitem");
    let there = f.head();
    settle(&mut h);
    click(&mut h, "Undo reset");
    settle(&mut h);
    wait_for(&mut h, "the refusal", |h| h.state().errors_showing().iter().any(|e| e.contains("moved")));
    assert_eq!(f.head(), there);
}

#[test]
fn a_remote_branch_whose_name_is_taken_goes_to_the_local_one() {
    let f = Fx::new();
    let bare = tempfile::tempdir().unwrap();
    let bare_path = bare.path().join("r.git");
    f.git.run(None, &["init", "-q", "--bare", "-b", "main", &bare_path.to_string_lossy()]).unwrap();
    f.git(&["remote", "add", "origin", &bare_path.to_string_lossy()]);
    f.git(&["push", "-q", "origin", "main"]);
    f.git(&["fetch", "-q", "origin"]);
    f.git(&["switch", "-q", "-c", "other"]);
    let mut h = f.harness(|_| {});
    let op = h.state().repos[0].data.check_out_remote("origin/main");
    assert_eq!(op.steps[0].args, ["switch", "main"], "not a second branch called main");
    h.state_mut().repos[0].queue_for_test(op);
    settle(&mut h);
    assert_eq!(f.git(&["symbolic-ref", "--short", "HEAD"]).trim(), "main");
}

#[test]
fn fast_forward_moves_a_branch_that_is_not_checked_out() {
    let f = Fx::new();
    let bare = tempfile::tempdir().unwrap();
    let bare_path = bare.path().join("r.git");
    f.git.run(None, &["init", "-q", "--bare", "-b", "main", &bare_path.to_string_lossy()]).unwrap();
    f.git(&["remote", "add", "origin", &bare_path.to_string_lossy()]);
    f.git(&["push", "-q", "-u", "origin", "main"]);
    f.git(&["switch", "-q", "-c", "side"]);
    f.git(&["push", "-q", "origin", "side:main"]);
    f.write("b.txt", "b\n");
    f.commit("ahead on side");
    f.git(&["push", "-q", "origin", "side:main"]);
    let tip = f.head();
    f.git(&["fetch", "-q", "origin"]);
    let mut h = f.harness(|_| {});
    let remotes = h.state().repos[0].data.remote_names();
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::fast_forward_branch("main", "origin/main", &remotes));
    settle(&mut h);
    assert_eq!(f.git(&["rev-parse", "refs/heads/main"]).trim(), tip);
    assert!(h.state().errors_showing().is_empty(), "{:?}", h.state().errors_showing());
    assert_eq!(f.git(&["symbolic-ref", "--short", "HEAD"]).trim(), "side", "and nothing else moved");
}

#[test]
fn cleaning_up_deletes_whats_ticked_and_can_be_undone() {
    let f = Fx::new();
    f.git(&["branch", "merged-one"]);
    f.git(&["branch", "merged-two"]);
    f.git(&["switch", "-q", "-c", "keep-me"]);
    f.write("k.txt", "k\n");
    f.commit("not merged");
    f.git(&["switch", "-q", "main"]);
    let mut h = f.harness(|s| s.confirm_destructive = false);
    open(&mut h, Tab::Prune(Box::default()));
    wait_for(&mut h, "the list", |h| h.query_by_role_and_label(Role::CheckBox, "merged-one").is_some());
    assert!(h.query_by_role_and_label(Role::CheckBox, "keep-me").is_none(), "work in progress isn't offered");
    h.get_by_role_and_label(Role::CheckBox, "merged-two").click();
    h.step();
    h.step();
    click(&mut h, "Delete 1 branch");
    settle(&mut h);
    assert_eq!(f.git(&["branch", "--list", "merged-one"]), "");
    assert_ne!(f.git(&["branch", "--list", "merged-two"]), "", "it was unticked");
    click(&mut h, "Undo delete of branch merged-one");
    settle(&mut h);
    assert_ne!(f.git(&["branch", "--list", "merged-one"]), "");
}

#[test]
fn the_toolbars_pull_stashes_when_the_setting_says_to() {
    let f = Fx::new();
    let bare = tempfile::tempdir().unwrap();
    let bare_path = bare.path().join("r.git");
    f.git.run(None, &["init", "-q", "--bare", "-b", "main", &bare_path.to_string_lossy()]).unwrap();
    f.git(&["remote", "add", "origin", &bare_path.to_string_lossy()]);
    f.git(&["push", "-q", "-u", "origin", "main"]);
    f.write("a.txt", "two\n");
    f.commit("second");
    f.git(&["push", "-q", "origin", "main"]);
    f.git(&["reset", "-q", "--hard", "HEAD~1"]);
    f.write("a.txt", "mine\n");
    f.git(&["fetch", "-q", "origin"]);
    // In the way of what's coming, so without the stash the pull is refused.
    let mut h = f.harness(|s| {
        s.pull_autostash = true;
        s.pull_mode = "merge".to_string();
    });
    click(&mut h, "Pull 1");
    settle(&mut h);
    let log = f.git(&["log", "--format=%s", "-1"]);
    assert_eq!(log.trim(), "second", "{:?}", h.state().errors_showing());
    assert_ne!(f.git(&["status", "--porcelain"]), "", "its changes came back, in conflict or merged");
}

#[test]
fn undo_commit_can_be_redone() {
    let f = Fx::new();
    f.write("a.txt", "two\n");
    f.commit("second");
    let tip = f.head();
    let mut h = f.harness(|s| s.confirm_destructive = false);
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::undo_commit());
    settle(&mut h);
    assert_ne!(f.head(), tip);
    click(&mut h, "Redo commit");
    settle(&mut h);
    assert_eq!(f.head(), tip);
}

// ---- the update check, against a mock on this machine

fn release_server(reply: String) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases/latest", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { return };
            let mut b = [0u8; 2048];
            let _ = s.read(&mut b);
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
        }
    });
    (url, asked)
}

fn newer_release() -> String {
    serde_json::json!({"tag_name":"v99.0.0","html_url":"http://127.0.0.1:9/r","body":"Notes"}).to_string()
}

#[test]
fn nothing_asks_about_updates_unless_it_was_turned_on() {
    let (url, asked) = release_server(newer_release());
    let f = Fx::new();
    let mut h = f.harness(|s| {
        s.check_updates = false;
        s.update_url = url;
    });
    h.state_mut().allow_scheduled_update_check_for_test();
    settle(&mut h);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[test]
fn the_check_is_on_unless_turned_off_and_an_old_settings_file_gets_it_too() {
    assert!(Settings::default().check_updates);
    // Before 0.8 the setting was off unless turned on, under another name.
    let old: Settings = serde_json::from_str(r#"{"check_updates": false}"#).unwrap();
    assert!(old.check_updates);
    let off: Settings = serde_json::from_str(r#"{"update_check": false}"#).unwrap();
    assert!(!off.check_updates);
}

#[test]
fn a_scheduled_check_says_what_it_found_once_a_day_only() {
    let (url, asked) = release_server(newer_release());
    let f = Fx::new();
    let mut h = f.harness(|s| {
        s.check_updates = true;
        s.update_url = url.clone();
    });
    h.state_mut().allow_scheduled_update_check_for_test();
    // Not by its toast, which can come and go while the window's still settling on a busy machine.
    wait_for(&mut h, "the check's answer", |h| h.state().update_found_version() == Some("99.0.0"));
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(h.state().settings.last_update_check > 0, "so the next run waits");

    let (url2, asked2) = release_server(newer_release());
    let mut h = f.harness(|s| {
        s.check_updates = true;
        s.update_url = url2;
        s.last_update_check = gitem_core::util::now_ts() - 60;
    });
    h.state_mut().allow_scheduled_update_check_for_test();
    settle(&mut h);
    assert_eq!(asked2.load(std::sync::atomic::Ordering::SeqCst), 0, "asked a minute ago");
}

#[test]
fn asking_from_about_answers_either_way_and_opens_nothing_by_itself() {
    let (url, asked) = release_server(serde_json::json!({"tag_name":"v0.0.1","html_url":"http://127.0.0.1:9/r"}).to_string());
    let f = Fx::new();
    let mut h = f.harness(|s| s.update_url = url);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
    h.state_mut().apply_about_for_test();
    click(&mut h, "Check for updates");
    wait_for_text(&mut h, "This is the newest release.");

    let (url, _) = release_server(newer_release());
    let mut h = f.harness(|s| s.update_url = url);
    h.state_mut().apply_about_for_test();
    click(&mut h, "Check for updates");
    wait_for_label(&mut h, "Open its page");
    assert!(h.query_by_label_contains("Version 99.0.0 is available").is_some());
    // An address from Settings can say there's a release. Only gitem's own releases are installed.
    assert!(h.query_by_label("Update and restart").is_none());

    // A broken address is said in the box and isn't an error window.
    let mut h = f.harness(|s| s.update_url = "http://example.invalid/latest".to_string());
    h.state_mut().apply_about_for_test();
    click(&mut h, "Check for updates");
    wait_for_text(&mut h, "Couldn't find out");
    assert!(h.state().errors_showing().is_empty());
}

#[test]
fn settings_ask_now_and_carry_the_offer_like_about() {
    let workflow = || Tab::Settings(Box::new(gitem::views::settings::SettingsView::on_page("Workflow")));
    let (url, asked) = release_server(serde_json::json!({"tag_name":"v0.0.1","html_url":"http://127.0.0.1:9/r"}).to_string());
    let f = Fx::new();
    let mut h = f.harness(|s| s.update_url = url);
    open(&mut h, workflow());
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0, "opening the page asks nothing");
    h.get_by_label("Check now").scroll_to_me();
    settle(&mut h);
    click(&mut h, "Check now");
    wait_for_text(&mut h, "This is the newest release.");

    let (url, _) = release_server(newer_release());
    let mut h = f.harness(|s| s.update_url = url);
    open(&mut h, workflow());
    h.get_by_label("Check now").scroll_to_me();
    settle(&mut h);
    click(&mut h, "Check now");
    wait_for_label(&mut h, "Open its page");
    assert!(h.query_by_label_contains("Version 99.0.0 is available").is_some());
    // Asked for here, so it's answered here and not in the corner as well.
    assert!(h.query_by_label("Later").is_none());
}

// ---- installing an update, from a mock of the releases on this machine

/// Serves `files` by path, and counts what was asked for.
fn file_server(files: impl Fn(&str) -> Vec<(String, Vec<u8>)> + Send + 'static) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (log, served) = (asked.clone(), files(&base));
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { return };
            let mut b = [0u8; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let request = String::from_utf8_lossy(&b[..n]).to_string();
            let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
            log.lock().unwrap().push(path.clone());
            match served.iter().find(|(p, _)| *p == path) {
                Some((_, body)) => {
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(body);
                }
                None => {
                    let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        }
    });
    (base, asked)
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A release's archive for this system as the release workflow makes it: one folder, with the
/// program in it. Made by the system's tar, which is also what unpacks it.
fn release_archive(dir: &std::path::Path, version: &str, program: &str, contents: &str) -> (String, Vec<u8>) {
    let kind = gitem_core::update::Install::Program;
    let name = gitem_core::update::asset_name(version, &kind, std::env::consts::OS, std::env::consts::ARCH).expect("a build for this system");
    let folder = name.trim_end_matches(".zip").trim_end_matches(".tar.gz").to_string();
    std::fs::create_dir_all(dir.join(&folder)).unwrap();
    std::fs::write(dir.join(&folder).join(program), contents).unwrap();
    let tar = if cfg!(windows) { std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("tar.exe") } else { "tar".into() };
    let made = std::process::Command::new(tar).current_dir(dir).args(["-a", "-cf", &name, &folder]).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let bytes = std::fs::read(dir.join(&name)).unwrap();
    (name, bytes)
}

struct UpdateFx {
    _dir: tempfile::TempDir,
    exe: PathBuf,
    base: String,
    asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

/// A copy of gitem in a folder of its own, and releases that offer 99.0.0 for it. `sums` is what
/// the release's SHA256SUMS says the archive hashes to, given what it really does.
fn update_fx(sums: impl Fn(&str) -> String + Send + 'static) -> UpdateFx {
    let dir = tempfile::tempdir().unwrap();
    let program = if cfg!(windows) { "gitem.exe" } else { "gitem" };
    let exe = dir.path().join("app").join(program);
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, "the old program").unwrap();
    let (name, archive) = release_archive(&dir.path().join("made"), "99.0.0", program, "the new program");
    let (base, asked) = file_server(move |base| {
        let release = serde_json::json!({"tag_name":"v99.0.0","html_url":"http://127.0.0.1:9/r","assets":[
            {"name": name, "browser_download_url": format!("{base}/dl/{name}"), "size": archive.len()},
            {"name": "SHA256SUMS", "browser_download_url": format!("{base}/dl/SHA256SUMS")},
        ]});
        vec![
            ("/releases/latest".to_string(), release.to_string().into_bytes()),
            ("/dl/SHA256SUMS".to_string(), format!("{}  {name}\n", sums(&sha256(&archive))).into_bytes()),
            (format!("/dl/{name}"), archive.clone()),
        ]
    });
    UpdateFx { _dir: dir, exe, base, asked }
}

impl UpdateFx {
    fn harness(&self, f: &Fx) -> Harness<'static, GitemApp> {
        let url = format!("{}/releases/latest", self.base);
        let mut h = f.harness(|s| s.update_url = url);
        h.state_mut().update_target_for_test(self.exe.clone(), format!("{}/dl/", self.base));
        h.state_mut().allow_scheduled_update_check_for_test();
        h
    }

    fn downloads(&self) -> usize {
        self.asked.lock().unwrap().iter().filter(|p| p.starts_with("/dl/")).count()
    }
}

#[test]
fn an_update_is_offered_downloads_nothing_until_asked_and_then_replaces_the_program() {
    let u = update_fx(|real| real.to_string());
    let f = Fx::new();
    let mut h = u.harness(&f);
    // Found by the daily look: offered in the corner, with nothing fetched yet.
    wait_for_label(&mut h, "Update and restart");
    settle(&mut h);
    assert_eq!(u.downloads(), 0, "{:?}", u.asked.lock().unwrap());
    assert_eq!(std::fs::read_to_string(&u.exe).unwrap(), "the old program");

    click(&mut h, "Update and restart");
    wait_for(&mut h, "the install", |h| h.state().update_installed_for_test().is_some() || h.state().update_error_for_test().is_some());
    assert_eq!(h.state().update_error_for_test(), None);
    assert_eq!(std::fs::read_to_string(&u.exe).unwrap(), "the new program");
    assert_eq!(h.state().update_installed_for_test(), Some(u.exe.as_path()), "what the restart starts");
    assert_eq!(u.downloads(), 2, "the checksums and the archive");
    let left: Vec<String> = std::fs::read_dir(u.exe.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let expected = if cfg!(windows) { vec!["gitem.exe".to_string(), "gitem.exe.old".to_string()] } else { vec!["gitem".to_string()] };
    assert_eq!({ let mut l = left; l.sort(); l }, expected, "nothing else is left beside it");
}

#[test]
fn a_download_the_checksums_dont_describe_is_not_installed() {
    let u = update_fx(|_| "0".repeat(64));
    let f = Fx::new();
    let mut h = u.harness(&f);
    click(&mut h, "Update and restart");
    wait_for(&mut h, "the refusal", |h| h.state().update_error_for_test().is_some());
    assert!(h.state().update_error_for_test().unwrap().contains("checksums"), "{:?}", h.state().update_error_for_test());
    wait_for_text(&mut h, "The update wasn't installed");
    assert_eq!(std::fs::read_to_string(&u.exe).unwrap(), "the old program");
    assert_eq!(h.state().update_installed_for_test(), None);
    assert_eq!(std::fs::read_dir(u.exe.parent().unwrap()).unwrap().count(), 1, "the download is gone too");
    // And it can be tried again.
    assert!(h.query_by_label("Update and restart").is_some());
}

#[test]
fn later_puts_the_offer_away_and_about_still_has_it() {
    let u = update_fx(|real| real.to_string());
    let f = Fx::new();
    let mut h = u.harness(&f);
    click(&mut h, "Later");
    settle(&mut h);
    assert!(h.query_by_label("Update and restart").is_none());
    h.state_mut().apply_about_for_test();
    wait_for_label(&mut h, "Update and restart");
    assert_eq!(u.downloads(), 0);
}

// ---- workspaces

fn other_repo(f: &Fx, name: &str, remote: &std::path::Path) -> PathBuf {
    let path = f.beside(name);
    let p = path.to_string_lossy().replace('\\', "/");
    f.git.run(None, &["clone", "-q", &remote.to_string_lossy().replace('\\', "/"), &p]).unwrap();
    for (k, v) in [("user.name", "T"), ("user.email", "t@example.com")] {
        f.git.run(Some(&path), &["config", k, v]).unwrap();
    }
    path
}

#[test]
fn pull_all_goes_through_a_workspace_and_reports_failures_once() {
    let f = Fx::new();
    let bare = f.beside("r.git");
    f.git.run(None, &["init", "-q", "--bare", "-b", "main", &bare.to_string_lossy().replace('\\', "/")]).unwrap();
    f.git(&["remote", "add", "origin", &bare.to_string_lossy().replace('\\', "/")]);
    f.git(&["push", "-q", "-u", "origin", "main"]);
    let (one, two) = (other_repo(&f, "one", &bare), other_repo(&f, "two", &bare));
    f.write("a.txt", "new\n");
    f.commit("on the remote");
    f.git(&["push", "-q", "origin", "main"]);
    let tip = f.head();
    let missing = f.beside("not-there");
    let list: Vec<String> = [&one, &two, &missing, &one.join("no")].iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    let mut h = f.harness(|s| s.workspaces = vec![gitem_core::settings::Workspace { name: "All".to_string(), repos: list }]);
    open(&mut h, Tab::home());
    click(&mut h, "All");
    settle(&mut h);
    click(&mut h, "Pull all");
    wait_for(&mut h, "the report", |h| !h.state().errors_showing().is_empty());
    let shown = h.state().errors_showing().to_vec();
    assert_eq!(shown.len(), 1, "one report for all of them: {shown:?}");
    assert!(shown[0].contains("Pulled 2 repositories") && shown[0].contains("2 didn't work"), "{shown:?}");
    for p in [&one, &two] {
        assert_eq!(f.git.run(Some(p), &["rev-parse", "HEAD"]).unwrap().text().trim(), tip);
    }
}

// ---- small things

#[test]
fn a_bare_repository_is_called_that() {
    let f = Fx::new();
    let bare = f.beside("b.git");
    f.git.run(None, &["init", "-q", "--bare", &bare.to_string_lossy().replace('\\', "/")]).unwrap();
    let mut h = f.harness(|_| {});
    let ctx = h.ctx.clone();
    h.state_mut().apply_action(&ctx, gitem::action::Action::OpenRepo(bare));
    wait_for(&mut h, "the message", |h| !h.state().errors_showing().is_empty());
    assert!(h.state().errors_showing()[0].contains("is a bare repository"), "{:?}", h.state().errors_showing());
}

#[test]
fn the_palette_reaches_a_stash_drop_and_it_can_be_undone() {
    let f = Fx::new();
    f.write("a.txt", "stashed\n");
    f.git(&["stash", "push", "-q", "-m", "saved work"]);
    let mut h = f.harness(|_| {});
    h.state_mut().open_palette_with(">Drop a Stash");
    h.step();
    h.key_press(egui::Key::Enter);
    wait_for_label(&mut h, "Drop a stash");
    let name = {
        let st = &h.state().repos[0].data.stashes()[0];
        format!("{}: {}", st.selector, st.message)
    };
    h.state_mut().form_set_for_test("s", &name);
    click(&mut h, "Drop");
    wait_for_text(&mut h, "Drop stash@{0}");
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(250) {
        h.step();
    }
    h.query_all_by_label("Drop").last().unwrap().click();
    h.step();
    settle(&mut h);
    assert_eq!(f.git(&["stash", "list"]), "");
    let ctx = h.ctx.clone();
    h.state_mut().apply_action(&ctx, gitem::action::Action::UndoLast);
    wait_for_text(&mut h, "Undo drop of 1 stash");
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(250) {
        h.step();
    }
    h.query_all_by_label("Undo drop of 1 stash").last().unwrap().click();
    h.step();
    settle(&mut h);
    assert!(f.git(&["stash", "list"]).contains("saved work"));
}

#[test]
fn zen_mode_comes_through_its_own_action() {
    let f = Fx::new();
    let mut h = f.harness(|_| {});
    let ctx = h.ctx.clone();
    h.state_mut().apply_action(&ctx, gitem::action::Action::ToggleZen);
    assert!(!h.state().repos[0].panels_showing());
    h.state_mut().apply_action(&ctx, gitem::action::Action::ToggleZen);
    assert!(h.state().repos[0].panels_showing());
}

#[test]
fn searching_contents_opens_the_file_and_works_at_a_revision() {
    let f = Fx::new();
    f.write("src.txt", "alpha\nneedle here\nomega\n");
    f.commit("with a needle");
    f.write("src.txt", "alpha\nomega\n");
    f.commit("without it");
    // Gone from the working tree, at the commit before: plain text, a regex, and an option
    // posing as a revision, which isn't run.
    use gitem_core::textsearch::{Query, Request, Scope};
    let search = |text: &str, rev: &str, regex: bool, case_sensitive: bool| {
        let query = Query { text: text.into(), regex, case_sensitive, ..Default::default() };
        let scope = if rev.is_empty() { Scope::WorkingTree { folder: None } } else { Scope::Revision(rev.into()) };
        gitem_core::textsearch::start(Request { root: f.root.clone(), query, scope, overlay: Default::default(), git: Some(f.git.clone()) }, || {}).unwrap().collect()
    };
    assert!(search("needle", "", false, false).0.is_empty());
    let (found, _) = search("NEEDLE", "HEAD~1", false, false);
    assert_eq!((found.len(), found[0].path.as_str(), found[0].lines[0].line, found[0].lines[0].preview.as_str()), (1, "src.txt", 2, "needle here"));
    assert!(search("NEEDLE", "HEAD~1", false, true).0.is_empty(), "case counts when asked");
    assert_eq!(search("n[e]+dle", "HEAD~1", true, false).0.len(), 1);
    assert!(search("n[e]+dle", "HEAD~1", false, false).0.is_empty(), "plain text unless asked");
    let (found, summary) = search("x", "--output=evil", false, false);
    assert!(found.is_empty() && !summary.errors.is_empty(), "a revision can't be an option");

    let mut h = f.harness(|_| {});
    let mut view = gitem::views::find::FindView::looking_for("needle", None);
    view.within = gitem::views::find::Within::Revision;
    view.rev = "HEAD~1".into();
    h.state_mut().repos[0].open_tab(Tab::Grep(Box::new(view)));
    h.step();
    wait_for_label(&mut h, "2: needle here");
    click(&mut h, "2: needle here");
    settle(&mut h);
    assert!(h.state().repos[0].dock.iter_all_tabs().any(|(_, t)| matches!(t, Tab::File(v) if v.path == "src.txt" && v.rev.as_deref() == Some("HEAD~1"))), "at the revision it was found in");
}

#[test]
fn a_commit_template_and_recent_messages_are_there_to_use() {
    let f = Fx::new();
    let t = f.beside("tmpl.txt");
    std::fs::write(&t, "# a comment\nfeat: \n\nBecause\n").unwrap();
    f.git(&["config", "commit.template", &t.to_string_lossy().replace('\\', "/")]);
    let repo = gitem_core::Repo::open(f.git.clone(), &f.root).unwrap();
    assert_eq!(repo.commit_template().as_deref(), Some("feat: \n\nBecause"));
    assert_eq!(repo.recent_messages(5).unwrap(), vec!["first".to_string()]);
    f.write("a.txt", "b\n");
    f.git(&["add", "-A"]);
    f.git(&["commit", "-q", "-m", "first"]);
    f.write("a.txt", "c\n");
    f.git(&["add", "-A"]);
    f.git(&["commit", "-q", "--author=Someone <s@example.com>", "-m", "not mine"]);
    assert_eq!(repo.recent_messages(5).unwrap(), vec!["first".to_string()], "repeats go, and others' too");
}

#[test]
fn amend_can_reset_author_and_date() {
    let f = Fx::new();
    f.git(&["commit", "-q", "--amend", "--no-edit", "--author=Other <o@example.com>", "--date=2001-01-01T00:00:00"]);
    let run = |o: gitem_core::ops::CommitOpts| gitem_core::ops::commit(&o).run(&f.git, Some(&f.root), None, &mut |_| {}).unwrap();
    run(gitem_core::ops::CommitOpts { message: "m".into(), amend: true, reset_date: true, ..Default::default() });
    let (who, year) = (f.git(&["log", "-1", "--format=%ae"]), f.git(&["log", "-1", "--format=%ad", "--date=format:%Y"]));
    assert_eq!(who.trim(), "o@example.com");
    assert_ne!(year.trim(), "2001");
    run(gitem_core::ops::CommitOpts { message: "m".into(), amend: true, reset_author: true, ..Default::default() });
    assert_eq!(f.git(&["log", "-1", "--format=%ae"]).trim(), "test@example.com");
}

#[test]
fn amending_a_pushed_commit_says_what_that_means() {
    let f = Fx::new();
    let bare = f.beside("r.git");
    f.git.run(None, &["init", "-q", "--bare", "-b", "main", &bare.to_string_lossy().replace('\\', "/")]).unwrap();
    f.git(&["remote", "add", "origin", &bare.to_string_lossy().replace('\\', "/")]);
    f.git(&["push", "-q", "-u", "origin", "main"]);
    let mut h = f.harness(|_| {});
    open(&mut h, Tab::changes());
    click(&mut h, "Amend");
    wait_for_text(&mut h, "already on origin/main");
}

#[test]
fn a_force_push_of_the_default_branch_is_asked_about_even_with_a_lease() {
    use gitem::action::Action;
    let mut form = gitem::forms::push_form_guarding(Some("main".into()), vec!["origin".into()], true, true, "main".into());
    form.set_for_test("lease", "1");
    let got = form.submit_for_test().unwrap();
    assert!(matches!(&got[0], Action::Confirm { title, .. } if title == "Rewrite the default branch"));
    let mut other = gitem::forms::push_form_guarding(Some("topic".into()), vec!["origin".into()], true, true, "main".into());
    other.set_for_test("lease", "1");
    assert!(matches!(&other.submit_for_test().unwrap()[0], Action::Run(_)), "any other branch goes straight through");
}

#[test]
fn start_work_can_start_the_agent_and_only_its_own_command_reaches_the_terminal() {
    use gitem::action::Action;
    let f = Fx::new();
    let repo = gitem_core::Repo::open(f.git.clone(), &f.root).unwrap();
    let issue = gitem_core::forge::Issue { id: "#5".into(), title: "& del everything".into(), ..Default::default() };
    let mut form = gitem::views::launchpad::start_work_form_with_agent(&repo, &issue, "", None, "fake-agent");
    form.set_for_test("agent", "1");
    let got = form.submit_for_test().unwrap();
    let Action::RunThen(_, then) = &got[0] else { panic!("the agent starts after the branch does") };
    let Action::OpenTerminal(dir, Some(cmd)) = &**then else { panic!("a terminal") };
    assert_eq!(cmd, "fake-agent");
    assert_eq!(dir, &repo.root);
    let mut plain = gitem::views::launchpad::start_work_form_with_agent(&repo, &issue, "", None, "");
    assert!(matches!(&plain.submit_for_test().unwrap()[0], Action::Run(_)));
}

#[test]
fn run_then_goes_on_only_if_it_worked() {
    use gitem::action::Action;
    let f = Fx::new();
    let mut h = f.harness(|_| {});
    let ctx = h.ctx.clone();
    h.state_mut().apply_action(&ctx, Action::RunThen(gitem_core::ops::branch_create("made", None, false), Box::new(Action::done("then this"))));
    wait_for_text(&mut h, "then this");
    settle(&mut h);
    h.state_mut().apply_action(&ctx, Action::RunThen(gitem_core::ops::branch_create("made", None, false), Box::new(Action::done("not this"))));
    settle(&mut h);
    assert!(h.query_by_label_contains("not this").is_none());
    assert!(!h.state().errors_showing().is_empty());
}

#[test]
fn settings_export_and_import_keep_what_belongs_here() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("copy.json");
    let there = Settings { start_work_format: "x-${id}".into(), recent_repos: vec!["there".into()], ..Default::default() };
    there.export_to(&file).unwrap();
    let mut here = Settings { recent_repos: vec!["here".into()], ..Default::default() };
    here.import_from(&file).unwrap();
    assert_eq!(here.start_work_format, "x-${id}");
    assert_eq!(here.recent_repos, ["here"]);

    std::fs::write(&file, "not json").unwrap();
    let before = here.start_work_format.clone();
    assert!(here.import_from(&file).unwrap_err().contains("isn't a gitem settings file"));
    assert_eq!(here.start_work_format, before);
    let mut form = gitem::views::settings::import_settings_form();
    form.set_for_test("path", &file.to_string_lossy());
    assert!(form.submit_for_test().is_err(), "said in the form");
}

#[test]
fn recursing_adds_itself_to_pull_and_check_out_only() {
    use gitem_core::ops;
    assert_eq!(ops::recursing_submodules(ops::checkout("x")).steps[0].args[..2], ["switch", "--recurse-submodules"]);
    assert_eq!(ops::recursing_submodules(ops::pull(ops::PullMode::FfOnly, false)).steps[0].args[..2], ["pull", "--recurse-submodules"]);
    assert_eq!(ops::recursing_submodules(ops::stage_all()).steps[0].args, ops::stage_all().steps[0].args);
}

#[test]
fn a_conflict_is_predicted_at_the_commit_it_would_stop_at() {
    let f = Fx::new();
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("t.txt", "t\n");
    f.commit("harmless");
    let harmless = f.head();
    f.write("a.txt", "topic\n");
    f.commit("touches a");
    let touching = f.head();
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "main\n");
    f.commit("on main");
    let repo = gitem_core::Repo::open(f.git.clone(), &f.root).unwrap();
    let before = (f.git(&["status", "--porcelain"]), f.head());
    assert_eq!(repo.predict_replay("main", std::slice::from_ref(&harmless)).unwrap(), None);
    assert_eq!(repo.predict_replay("main", &[harmless, touching.clone()]).unwrap(), Some((touching, vec!["a.txt".to_string()])));
    assert_eq!((f.git(&["status", "--porcelain"]), f.head()), before, "and nothing moved");
}

#[test]
fn the_rebase_view_reports_what_it_predicts() {
    let f = Fx::new();
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("a.txt", "topic\n");
    f.commit("touches a");
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "main\n");
    f.commit("on main");
    f.git(&["switch", "-q", "topic"]);
    let mut h = f.harness(|_| {});
    open(&mut h, Tab::rebase(Some("main".to_string())));
    click(&mut h, "Check for conflicts");
    wait_for_text(&mut h, "will conflict in a.txt");
}

#[test]
fn find_in_a_diff_counts_and_moves_through_matches() {
    let f = Fx::new();
    let many: String = (0..40).map(|i| format!("line {i}\n")).collect();
    f.write("a.txt", &many);
    f.commit("long");
    f.write("a.txt", &many.replace("line 3\n", "needle 3\n").replace("line 30\n", "needle 30\n"));
    let mut h = f.harness(|_| {});
    open(&mut h, Tab::diff(gitem_core::repo::DiffSource::Unstaged, Some("a.txt".to_string())));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.step();
    wait_for(&mut h, "the find box", |h| h.query_by_label_contains("Next match").is_some());
    let inputs = h.query_all_by_role(Role::TextInput).count();
    assert!(inputs >= 1);
    h.query_all_by_role(Role::TextInput).last().unwrap().focus();
    h.step();
    h.query_all_by_role(Role::TextInput).last().unwrap().type_text("NEEDLE");
    h.step();
    h.step();
    wait_for_text(&mut h, "1 of 2");
    click(&mut h, "Next match");
    wait_for_text(&mut h, "2 of 2");
    // A refresh reads the same diff again, as a file watcher does at any moment: the find
    // stays on the match it was at, and doesn't go back to the first.
    h.state_mut().repos[0].data.mark_changed();
    settle(&mut h);
    wait_for_text(&mut h, "2 of 2");
    click(&mut h, "Next match");
    wait_for_text(&mut h, "1 of 2");
}

// ---- one window, and keys

#[test]
fn a_launch_handed_over_opens_in_this_window() {
    let f = Fx::new();
    let other = f.beside("other");
    std::fs::create_dir(&other).unwrap();
    f.git.run(Some(&other), &["init", "-q", "-b", "main"]).unwrap();
    let mut h = f.harness(|_| {});
    let dir = tempfile::tempdir().unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().listen_in_for_test(&ctx, dir.path());
    assert!(gitem_core::instance::hand_off(dir.path(), &[other.to_string_lossy().into_owned()]));
    wait_for(&mut h, "the second tab", |h| h.state().repos.len() == 2);
}

#[test]
fn a_changed_key_does_the_command_and_the_old_one_no_longer_does() {
    use egui::{Key, Modifiers};
    let f = Fx::new();
    let mut h = f.harness(|s| {
        s.key_bindings.insert("settings".to_string(), "Alt+F7".to_string());
    });
    let has_settings = |h: &Harness<GitemApp>| h.state().repos[0].dock.iter_all_tabs().any(|(_, t)| matches!(t, Tab::Settings(_)));
    assert!(!has_settings(&h));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.step();
    h.step();
    assert!(!has_settings(&h), "the old keys do nothing now");
    h.key_press_modifiers(Modifiers::ALT, Key::F7);
    h.step();
    h.step();
    assert!(has_settings(&h));
}

// ---- FG-18: nothing here reaches the desktop, as the app's notifier is replaced.

static NOTICES: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

fn note_it(title: &str, body: &str) {
    NOTICES.lock().unwrap().push((title.to_string(), body.to_string()));
}

/// How many notices this took, by a title only this test uses.
fn notices_about(title: &str) -> Vec<(String, String)> {
    NOTICES.lock().unwrap().iter().filter(|(t, _)| t.starts_with(title)).cloned().collect()
}

fn run_failing(f: &Fx, title: &str, focused: bool, on: bool) -> Harness<'static, GitemApp> {
    let mut h = f.harness(|s| s.notify_when_done = on);
    h.state_mut().notifier = note_it;
    h.input_mut().focused = focused;
    h.step();
    let op = gitem_core::ops::GitOp::new(title).step(&["branch", "-d", "no-such-branch"]);
    h.state_mut().repos[0].queue_for_test(op);
    settle(&mut h);
    h
}

#[test]
fn a_failure_out_of_sight_notifies_once_when_turned_on_with_no_git_output() {
    let f = Fx::new();
    let _h = run_failing(&f, "Notice one", false, true);
    let got = notices_about("Notice one");
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "Notice one failed");
    assert!(!got[0].1.contains("no-such-branch"), "git's output stays out: {:?}", got[0].1);
}

#[test]
fn nothing_notifies_unless_turned_on_or_when_youre_looking_at_it() {
    assert!(!Settings::default().notify_when_done, "off unless turned on");
    let f = Fx::new();
    let _h = run_failing(&f, "Notice off", false, false);
    assert_eq!(notices_about("Notice off"), Vec::new(), "turned off");
    let _h = run_failing(&f, "Notice seen", true, true);
    assert_eq!(notices_about("Notice seen"), Vec::new(), "the window's in front");
}

#[test]
fn a_moments_work_that_worked_doesnt_notify() {
    let f = Fx::new();
    let mut h = f.harness(|s| s.notify_when_done = true);
    h.state_mut().notifier = note_it;
    h.input_mut().focused = false;
    h.step();
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::GitOp::new("Notice quick").step(&["branch", "made-here"]));
    settle(&mut h);
    assert_ne!(f.git(&["branch", "--list", "made-here"]), "");
    assert_eq!(notices_about("Notice quick"), Vec::new());
}

#[test]
fn undo_has_a_key() {
    use egui::{Key, Modifiers};
    let f = Fx::new();
    f.git(&["branch", "gone"]);
    let mut h = f.harness(|s| s.confirm_destructive = false);
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::branch_delete("gone", false));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND.plus(Modifiers::ALT), Key::Z);
    h.step();
    settle(&mut h);
    assert_ne!(f.git(&["branch", "--list", "gone"]), "");
}

#[test]
fn repository_tabs_can_be_moved_and_the_one_showing_stays() {
    let f = Fx::new();
    let other = f.beside("other");
    std::fs::create_dir(&other).unwrap();
    f.git.run(Some(&other), &["init", "-q", "-b", "main"]).unwrap();
    let mut h = f.harness(|_| {});
    let ctx = h.ctx.clone();
    h.state_mut().apply_action(&ctx, gitem::action::Action::OpenRepo(other));
    wait_for(&mut h, "the second tab", |h| h.state().repos.len() == 2);
    settle(&mut h);
    let first = h.state().repos[0].repo.root.clone();
    let showing = h.state().active;
    h.state_mut().move_repo_tab(0, 1);
    assert_eq!(h.state().repos[1].repo.root, first);
    assert_eq!(h.state().active, 1 - showing, "the same repository is showing");
}

fn commands_run(h: &Harness<GitemApp>, what: &str) -> usize {
    h.state().repos[0].repo.git.log.lock().unwrap().iter().filter(|c| c.command.contains(what)).count()
}

fn stacked_rebase_fixture(f: &Fx) {
    f.git(&["switch", "-q", "-c", "one"]);
    f.write("one.txt", "1\n");
    f.commit("on one");
    f.git(&["switch", "-q", "-c", "two"]);
    f.write("two.txt", "2\n");
    f.commit("on two");
    f.git(&["switch", "-q", "main"]);
    f.write("m.txt", "m\n");
    f.commit("on main");
    f.git(&["switch", "-q", "two"]);
}

#[test]
fn undoing_a_stack_rebase_from_the_toolbar_says_so_and_puts_the_branches_back() {
    let f = Fx::new();
    stacked_rebase_fixture(&f);
    let (one, two) = (f.git(&["rev-parse", "one"]), f.head());
    let mut h = f.harness(|_| {});
    h.state_mut().repos[0].queue_for_test(gitem_core::ops::rebase(&gitem_core::ops::RebaseOpts { onto: "main".to_string(), update_refs: true, ..Default::default() }));
    settle(&mut h);
    assert_ne!(f.git(&["rev-parse", "one"]), one);
    click(&mut h, "Undo rebase");
    wait_for_text(&mut h, "one goes back too");
    let t = Instant::now();
    while h.query_all_by_label("Undo rebase").count() < 2 {
        h.step();
        assert!(t.elapsed() < PATIENCE);
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(250) {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.query_all_by_label("Undo rebase").last().unwrap().click();
    h.step();
    settle(&mut h);
    assert_eq!(f.head(), two);
    assert_eq!(f.git(&["rev-parse", "one"]), one);
}

#[test]
fn a_restored_search_keeps_its_query_and_waits_to_be_run() {
    let f = Fx::new();
    let root = f.root.to_string_lossy().replace('\\', "/");
    let root = gitem_core::Repo::open(f.git.clone(), std::path::Path::new(&root)).unwrap().root.to_string_lossy().replace('\\', "/");
    let mut h = f.harness(|s| {
        s.session_tabs.insert(root, vec!["graph".to_string(), "search:first".to_string()]);
    });
    assert!(h.state().repos[0].dock.iter_all_tabs().any(|(_, t)| t.spec().as_deref() == Some("search:first")), "the session's tab came back");
    let before = commands_run(&h, "--grep");
    // Going to the tab, as a click on it would: asking for Search again leaves it as it is.
    h.state_mut().repos[0].open_tab(Tab::Search(Box::default()));
    h.step();
    settle(&mut h);
    wait_for_text(&mut h, "not run yet");
    assert_eq!(commands_run(&h, "--grep"), before, "nothing ran on its own");
    assert!(h.query_by_label_contains("1 commit").is_none());
    assert!(h.query_all_by_role(Role::TextInput).any(|n| n.value().as_deref() == Some("first")), "the query is in the box");
    // The tab has the same name.
    h.query_all_by_label("Search").last().unwrap().click();
    h.step();
    wait_for_text(&mut h, "1 commit");
    assert!(h.query_by_label_contains("not run yet").is_none());
    assert!(commands_run(&h, "--grep") > before);
}

#[test]
fn a_restored_compare_keeps_its_sides_and_waits_to_be_run() {
    let f = Fx::new();
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("t.txt", "t\n");
    f.commit("on topic");
    f.git(&["switch", "-q", "main"]);
    let spec = Tab::compare("main", "topic").spec().unwrap();
    assert_eq!(spec, "compare:main\ntopic");
    let mut h = f.harness(|_| {});
    let tab = Tab::from_spec(&spec).unwrap();
    assert_eq!(tab.spec().as_deref(), Some(spec.as_str()), "and it stays kept if left alone");
    h.state_mut().repos[0].open_tab(tab);
    h.step();
    settle(&mut h);
    wait_for_text(&mut h, "Kept from last time");
    assert!(h.query_by_label_contains("t.txt").is_none(), "nothing has run");
    click(&mut h, "Compare");
    wait_for_text(&mut h, "t.txt");
}

#[test]
fn session_specs_for_search_round_trip() {
    for spec in ["search", "search:fix login @:ann", "compare:a\nb"] {
        assert_eq!(Tab::from_spec(spec).unwrap().spec().as_deref(), Some(spec));
    }
    assert_eq!(Tab::search("x").spec().as_deref(), Some("search:x"));
}

fn git_claiming(dir: &std::path::Path, version: &str) -> PathBuf {
    #[cfg(windows)]
    let (name, text) = ("git.cmd", format!("@echo {version}\r\n"));
    #[cfg(not(windows))]
    let (name, text) = ("git", format!("#!/bin/sh\necho '{version}'\n"));
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    p
}

#[test]
fn check_for_conflicts_says_plainly_when_git_is_too_old() {
    let f = Fx::new();
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("a.txt", "topic\n");
    f.commit("touches a");
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "main\n");
    f.commit("on main");
    f.git(&["switch", "-q", "topic"]);
    let d = tempfile::tempdir().unwrap();
    let mut repo = gitem_core::Repo::open(f.git.clone(), &f.root).unwrap();

    repo.git.path = git_claiming(d.path(), "git version 2.39.5");
    let e = repo.predict_replay("main", &[]).unwrap_err().to_string();
    assert!(e.contains("needs git 2.40") && e.contains("this is git 2.39"), "{e}");

    let edge = tempfile::tempdir().unwrap();
    repo.git.path = git_claiming(edge.path(), "git version 2.40.0");
    assert_eq!(repo.predict_replay("main", &[]).unwrap(), None, "2.40 is enough");

    // In the app, once the plan has loaded with the real git.
    let mut h = f.harness(|_| {});
    open(&mut h, Tab::rebase(Some("main".to_string())));
    h.state_mut().repos[0].repo.git.path = git_claiming(d.path(), "git version 2.39.5");
    click(&mut h, "Check for conflicts");
    wait_for_text(&mut h, "Couldn't check for conflicts: this needs git 2.40 or newer, and this is git 2.39.");
}

#[test]
fn the_status_bar_sums_up_open_repositories_without_running_anything() {
    let f = Fx::new();
    let other = f.beside("other");
    std::fs::create_dir(&other).unwrap();
    let in_other = |a: &[&str]| f.git.run(Some(&other), a).unwrap().text();
    in_other(&["init", "-q", "-b", "trunk"]);
    for (k, v) in [("user.name", "T"), ("user.email", "t@example.com"), ("core.autocrlf", "false")] {
        in_other(&["config", k, v]);
    }
    std::fs::write(other.join("b.txt"), "b\n").unwrap();
    in_other(&["add", "-A"]);
    in_other(&["commit", "-q", "-m", "first"]);
    f.write("a.txt", "changed\n");
    let mut h = f.harness(|_| {});
    assert!(h.query_by_label_contains(" open").is_none(), "with one repository there's nothing to sum up");
    let ctx = h.ctx.clone();
    h.state_mut().open_repo(&ctx, &other, false);
    settle(&mut h);
    wait_for_label(&mut h, "2 open: 1 changed");

    // Frames with nothing going on, once all is read: not one more command in either repository.
    let counts = |h: &Harness<GitemApp>| h.state().repos.iter().map(|r| r.repo.git.log.lock().unwrap().len()).collect::<Vec<_>>();
    let before = counts(&h);
    for _ in 0..50 {
        h.step();
    }
    assert_eq!(counts(&h), before, "frames ran git");

    assert_eq!(h.state().active, 1);
    click(&mut h, "2 open: 1 changed");
    wait_for_text(&mut h, "other: trunk");
    click(&mut h, "repo: main, 1 changed");
    assert_eq!(h.state().active, 0, "and choosing one goes to it");
}
