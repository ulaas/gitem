//! Crash reports. A release build has no console, so a panic would otherwise just make
//! the window vanish. The report stays on this computer and the next launch offers it.
use std::backtrace::Backtrace;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gitem_core::runner::{CommandLog, LogEntry};
use gitem_core::{settings, util};

/// Enough to see what was going on, without filling the report.
const LAST_COMMANDS: usize = 15;
/// A crash on every launch shouldn't fill the disk.
const KEEP_REPORTS: usize = 20;

static GIT_LOG: OnceLock<CommandLog> = OnceLock::new();

/// Puts the app's git commands into later reports.
pub fn watch_git_log(log: CommandLog) {
    let _ = GIT_LOG.set(log);
}

/// Shows the crash as a message, for a window that's about to vanish. Only on the UI thread,
/// since a worker's panic doesn't end the app, and only in release builds, where there's no
/// console: a debug build's tests make it panic on purpose, with nobody to press OK.
#[cfg(windows)]
fn tell_the_user(thread: &str, report: Option<&Path>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
    if thread != "main" || (cfg!(debug_assertions) && std::env::var_os("GITEM_CRASH_BOX").is_none()) {
        return;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let saved = report.map_or("A report couldn't be saved.".to_string(), |p| format!("A report was saved here, and nothing was sent anywhere:\n{}", p.display()));
    let body = wide(&format!("gitem hit a bug and has to close.\n\nA commit message you were writing is saved, and comes back when you reopen this repository.\n\n{saved}"));
    let title = wide("gitem has to close");
    // Safe: both strings end in a zero and outlive the call, which blocks until it's answered.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    }
}

#[cfg(not(windows))]
fn tell_the_user(_thread: &str, _report: Option<&Path>) {}

/// Given to the copy that's started when the graphics device is lost: how many such starts in a
/// row this is. Read once, in `install_hook`, and not passed on to anything this copy starts.
pub const GRAPHICS_RESTART_VAR: &str = "GITEM_GRAPHICS_RESTART";
/// A driver that keeps failing mustn't mean a window that keeps reopening.
const GRAPHICS_RESTARTS: u32 = 3;
/// A copy that lasted this long was working, so losing the device again is a new event.
const SETTLED: Duration = Duration::from_secs(60);

static GRAPHICS_LOST: AtomicBool = AtomicBool::new(false);
static GRAPHICS_ATTEMPT: AtomicU32 = AtomicU32::new(0);
static STARTED: OnceLock<Instant> = OnceLock::new();

/// Whether this copy was started because the one before it lost its graphics device.
pub fn restarted_for_graphics() -> bool {
    GRAPHICS_ATTEMPT.load(Ordering::Relaxed) > 0
}

/// Asks the renderer to say when its device is taken away: a driver update or reset, or the
/// graphics card going. Nothing can be drawn after that, and eframe has no way back, so the
/// answer is a new copy of the app. Once, on the first frame.
pub fn watch_graphics(frame: &eframe::Frame) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let Some(state) = frame.wgpu_render_state() else { return };
    ONCE.call_once(|| {
        state.device.set_device_lost_callback(|reason, _| {
            // `Destroyed` is the device being let go of on the way out.
            if matches!(reason, eframe::wgpu::DeviceLostReason::Unknown) {
                GRAPHICS_LOST.store(true, Ordering::Relaxed);
            }
        });
    });
}

/// Whether a panic on the UI thread is the renderer finding its device gone, not a bug of ours.
/// The device says so itself, and these are what egui-wgpu and wgpu say when they hit it first.
fn is_graphics_loss(device_lost: bool, panic: &str) -> bool {
    device_lost || panic.contains("Failed to create staging buffer") || panic.to_ascii_lowercase().contains("device is lost")
}

/// Which start in a row the next one would be, or none when it's time to give up.
fn next_attempt(this_one: u32, alive: Duration) -> Option<u32> {
    let next = if alive < SETTLED { this_one + 1 } else { 1 };
    (next <= GRAPHICS_RESTARTS).then_some(next)
}

/// What the new copy is given: the folders this one was, unless it was started for something
/// that shouldn't happen twice, such as a link.
fn restart_args(args: &[String]) -> &[String] {
    if args.iter().any(|a| a.starts_with("--") || a.starts_with("gitem://")) { &[] } else { args }
}

/// Starts a new copy to take over from this one, whose graphics device is gone. False when
/// it wasn't started, and this one is on its own.
pub fn restart_for_graphics() -> bool {
    let alive = STARTED.get().map_or(SETTLED, Instant::elapsed);
    let Some(attempt) = next_attempt(GRAPHICS_ATTEMPT.load(Ordering::Relaxed), alive) else { return false };
    let Some(exe) = crate::app::running_program() else { return false };
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(exe).args(restart_args(&args)).env(GRAPHICS_RESTART_VAR, attempt.to_string()).spawn().is_ok()
}

/// For each frame: when the device has gone without a panic, there's still time to save
/// first. Ends this copy once a new one has been started.
pub fn restart_if_graphics_lost(save: impl FnOnce()) {
    if !GRAPHICS_LOST.swap(false, Ordering::Relaxed) {
        return;
    }
    save();
    if restart_for_graphics() {
        std::process::exit(0);
    }
}

/// Writes a report on any panic, then lets the default hook print its message too. A panic
/// that's the graphics device going away starts the app again instead of saying it hit a bug.
pub fn install_hook() {
    let _ = STARTED.set(Instant::now());
    if let Some(n) = std::env::var_os(GRAPHICS_RESTART_VAR) {
        GRAPHICS_ATTEMPT.store(n.to_str().and_then(|n| n.parse().ok()).unwrap_or(1), Ordering::Relaxed);
        // Or git, and a copy an update starts, would be given it too.
        // SAFETY: first thing in `main`, before any other thread exists.
        unsafe { std::env::remove_var(GRAPHICS_RESTART_VAR) };
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let panic = info.to_string();
        let graphics = thread == "main" && is_graphics_loss(GRAPHICS_LOST.load(Ordering::Relaxed), &panic);
        // Not `lock`: the panicking thread may be the one holding it.
        let commands: Vec<LogEntry> = GIT_LOG.get().and_then(|l| l.try_lock().ok()).map(|l| l.iter().rev().take(LAST_COMMANDS).rev().cloned().collect()).unwrap_or_default();
        let mut text = report(&thread, &panic, &Backtrace::force_capture().to_string(), &commands);
        if graphics {
            text.push_str("\nThe graphics device was lost (a driver update or reset), so gitem started again.\n");
        }
        // A failure here has nowhere to go, and must not cause a second panic.
        let saved = write_report(&settings::config_dir(), util::now_ts(), &text).ok();
        default_hook(info);
        if graphics && restart_for_graphics() {
            // Kept, but not a bug to offer at the next start.
            if let Some(report) = &saved {
                mark_seen(report);
            }
            std::process::exit(1);
        }
        tell_the_user(&thread, saved.as_deref());
    }));
}

fn report(thread: &str, panic: &str, backtrace: &str, commands: &[LogEntry]) -> String {
    let mut out = format!("gitem crash report\nversion: {}\ntime: {}\nos: {}\nthread: {thread}\n\n{panic}\n", crate::app::version_line(), util::format_date(util::now_ts()), std::env::consts::OS);
    out.push_str("\nlast git commands, oldest first:\n");
    if commands.is_empty() {
        out.push_str("  (none recorded)\n");
    }
    for c in commands {
        out.push_str(&format!("  [{}] {} (in {})\n", c.code, c.command, c.cwd));
    }
    out.push_str(&format!("\nbacktrace:\n{backtrace}\n"));
    out
}

fn write_report(dir: &Path, when: i64, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    // Two threads can panic within a second.
    let mut path = dir.join(format!("crash-{when}.log"));
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("crash-{when}-{n}.log"));
        n += 1;
    }
    std::fs::write(&path, text)?;
    Ok(path)
}

fn reports_in(dir: &Path, wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("crash-") && wanted(n)))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().map(|x| x.1).collect()
}

/// Reports nobody has seen yet, newest first. Also drops all but the latest few.
pub fn pending(dir: &Path) -> Vec<PathBuf> {
    let all = reports_in(dir, |n| n.ends_with(".log") || n.ends_with(".seen"));
    for old in all.iter().skip(KEEP_REPORTS) {
        let _ = std::fs::remove_file(old);
    }
    reports_in(dir, |n| n.ends_with(".log"))
}

/// Keeps the file, in case it's wanted later, but stops offering it.
pub fn mark_seen(report: &Path) {
    let _ = std::fs::rename(report, report.with_extension("seen"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(command: &str) -> LogEntry {
        LogEntry { command: command.into(), cwd: "C:/repo".into(), code: 1, millis: 3, output: "SHOULD NOT APPEAR".into(), is_write: true }
    }

    #[test]
    fn a_report_says_what_happened() {
        let text = report("main", "panicked at src/x.rs:1:2:\nboom", "0: frame", &[entry("git status"), entry("git push")]);
        for part in ["version: ", "thread: main", "boom", "src/x.rs:1:2", "[1] git status (in C:/repo)", "0: frame"] {
            assert!(text.contains(part), "no {part:?} in:\n{text}");
        }
        assert!(text.find("git status") < text.find("git push"), "oldest first");
        assert!(!text.contains("SHOULD NOT APPEAR"), "a command's output can hold file contents");
    }

    #[test]
    fn a_lost_graphics_device_is_told_from_a_bug() {
        // What 0.8.9 died of when a driver was updated under it.
        assert!(is_graphics_loss(false, "panicked at egui-wgpu-0.36.2\\src\\renderer.rs:984:17:\nFailed to create staging buffer for index data. Index count: 137964."));
        assert!(is_graphics_loss(false, "wgpu error: Validation Error\n  Parent device is lost"));
        assert!(is_graphics_loss(true, "anything, once the device has said so"));
        assert!(!is_graphics_loss(false, "index out of bounds: the len is 3 but the index is 7"));
    }

    #[test]
    fn restarts_for_graphics_give_up_when_they_dont_help() {
        let (at_once, later) = (Duration::from_secs(2), SETTLED + Duration::from_secs(1));
        assert_eq!(next_attempt(0, later), Some(1), "an ordinary copy starts one");
        assert_eq!(next_attempt(1, at_once), Some(2));
        assert_eq!(next_attempt(GRAPHICS_RESTARTS, at_once), None, "the driver isn't coming back");
        assert_eq!(next_attempt(GRAPHICS_RESTARTS, later), Some(1), "it worked for a while, so this is a new loss");
    }

    #[test]
    fn a_restart_reopens_folders_but_repeats_nothing_else() {
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(restart_args(&s(&["C:/repo", "D:/other"])), s(&["C:/repo", "D:/other"]));
        assert!(restart_args(&s(&["gitem://open?repo=C:/repo"])).is_empty());
        assert!(restart_args(&s(&["C:/repo", "--tab", "log"])).is_empty());
    }

    #[test]
    fn reports_are_offered_until_seen_and_never_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let first = write_report(d.path(), 100, "a").unwrap();
        let second = write_report(d.path(), 100, "b").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "a");
        assert_eq!(pending(d.path()).len(), 2);
        mark_seen(&first);
        assert_eq!(pending(d.path()), std::slice::from_ref(&second));
        assert!(first.with_extension("seen").exists(), "the file is kept");
        mark_seen(&second);
        assert!(pending(d.path()).is_empty());
    }

    #[test]
    fn old_reports_are_dropped() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..KEEP_REPORTS + 5 {
            write_report(d.path(), i as i64, "x").unwrap();
        }
        pending(d.path());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), KEEP_REPORTS);
    }

    #[test]
    fn a_missing_folder_means_no_reports() {
        assert!(pending(Path::new("does-not-exist-anywhere")).is_empty());
    }
}
