// No console window on Windows in release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use gitem::{app, standalone, views::Tab};

const USAGE: &str = "gitem [repository-path ...]

  --version       print the version and the commit this was built from

Helper modes, used by git:
  --credential-helper get|store|erase
  --edit-file FILE
  --rebase-editor TODO-FILE
  --apply-todo SOURCE TODO-FILE
  --difftool LEFT RIGHT
  --mergetool BASE LOCAL REMOTE MERGED

For coding agents:
  --mcp [PATH]    read-only MCP server over stdio

Links:
  gitem://open?repo=PATH[&commit=SHA][&file=PATH][&line=N]

Visual checks:
  --shot OUT.png [--tab NAME] [--file PATH] [--edit PATH] [--size WxH] [--palette QUERY]";

fn tab_by_name(name: &str) -> Option<Tab> {
    Some(match name {
        "credentials" => Tab::Credentials(Box::default()),
        "credentials:signing" => Tab::Credentials(Box::new(gitem::views::credentials::CredentialsView::on_signing())),
        // The same names a saved session uses.
        _ => match name.strip_prefix("settings:") {
            Some(page) => Tab::Settings(Box::new(gitem::views::settings::SettingsView::on_page(page))),
            None if name.starts_with("file:") => return None,
            None => return Tab::from_spec(name),
        },
    })
}

fn main() {
    // Ahead of everything, the crash hook included: a hostile file that crashes this mustn't leave a
    // report for the next launch to offer, and this mustn't read settings or open a window.
    if std::env::args_os().nth(1).is_some_and(|a| a == gitem::svg::CHILD_ARG) {
        std::process::exit(gitem::svg::child_main());
    }
    #[cfg(target_os = "macos")]
    app_bundle_path();
    gitem::crash::install_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(dispatch(&args));
}

/// Started as gitem.app from Finder, the Dock or Spotlight, PATH is only the system's folders, so
/// Homebrew's git, git-lfs, editors and what hooks run wouldn't be found. Only inside an app bundle:
/// a terminal's PATH is the user's own. Before any thread starts, as setting a variable must be.
#[cfg(target_os = "macos")]
fn app_bundle_path() {
    let in_bundle = std::env::current_exe().is_ok_and(|e| e.to_string_lossy().contains(".app/Contents/MacOS/"));
    if !in_bundle {
        return;
    }
    if let Some(path) = gitem_core::util::app_path(std::env::var_os("PATH").as_deref(), &gitem_core::util::system_paths(), |d| d.is_dir()) {
        // SAFETY: nothing else is running yet.
        unsafe { std::env::set_var("PATH", path) };
    }
}

fn dispatch(args: &[String]) -> i32 {
    // `ssh-keygen` is asking for the passphrase of the key it was started to make.
    if let Some(passphrase) = std::env::var_os(gitem_core::cred::KEY_PASSPHRASE_VAR) {
        // Not `println!`, which panics if there's nothing to write to.
        let written = writeln!(std::io::stdout(), "{}", passphrase.to_string_lossy());
        return if written.is_ok() { 0 } else { 1 };
    }
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!("{USAGE}");
            0
        }
        Some("--version" | "-V") => {
            println!("gitem {}", gitem::app::version_line());
            0
        }
        // Lets a test crash the real binary. Release builds treat it as an unknown option.
        Some("--test-panic") if cfg!(debug_assertions) => panic!("a panic asked for by a test"),
        Some("--credential-helper") => gitem_core::cred::helper_main(args.get(1).map(String::as_str).unwrap_or("")),
        Some("--mcp") => gitem_core::mcp::serve(std::path::Path::new(args.get(1).map_or(".", String::as_str))),
        Some("--edit-file") if args.len() >= 2 => standalone::edit_file(PathBuf::from(&args[1])),
        Some("--rebase-editor") if args.len() >= 2 => standalone::rebase_editor(PathBuf::from(&args[1])),
        Some("--apply-todo") if args.len() >= 3 => apply_todo(&args[1], &args[2]),
        Some("--difftool") if args.len() >= 3 => standalone::difftool(args[1].clone(), args[2].clone()),
        Some("--mergetool") if args.len() >= 5 => standalone::mergetool(args[1].clone().into(), args[2].clone().into(), args[3].clone().into(), args[4].clone().into()),
        // Git and ssh pass only the prompt text and set our marker variable.
        Some(prompt) if std::env::var_os("GITEM_ASKPASS").is_some() && !prompt.starts_with("--") => standalone::askpass(prompt.to_string()),
        _ => run_app(args),
    }
}

/// Sequence-editor mode for in-app rebases: the list is already decided.
fn apply_todo(source: &str, todo: &str) -> i32 {
    let result = std::fs::read_to_string(source).and_then(|plan| {
        let generated = std::fs::read_to_string(todo).unwrap_or_default();
        std::fs::write(todo, gitem_core::rebase::merge_plan(&generated, &plan))
    });
    let _ = std::fs::remove_file(source);
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("gitem: {e}");
            1
        }
    }
}

fn run_app(args: &[String]) -> i32 {
    let mut paths = Vec::new();
    let mut shot = None;
    let mut tabs: Vec<Tab> = Vec::new();
    let mut size = [1500.0f32, 940.0];
    let mut inspect = None;
    let mut palette = None;
    let mut link = None;
    let mut link_text = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--shot" => shot = it.next().map(PathBuf::from),
            "--tab" => {
                if let Some(t) = it.next().and_then(|n| tab_by_name(n)) {
                    tabs.push(t);
                }
            }
            "--file" => {
                if let Some(f) = it.next() {
                    tabs.push(Tab::file(f, None, None));
                }
            }
            "--edit" => {
                if let Some(f) = it.next() {
                    tabs.push(Tab::editor(f, None, true));
                }
            }
            "--changes-file" => {
                if let Some(f) = it.next() {
                    tabs.push(Tab::Changes(Box::new(gitem::views::changes::ChangesView::showing(f))));
                }
            }
            "--visual" => {
                if let Some(f) = it.next() {
                    tabs.push(Tab::visual(f));
                }
            }
            "--merge" => {
                if let Some(f) = it.next() {
                    tabs.push(Tab::merge(f));
                }
            }
            "--diff-commit" => {
                if let Some(f) = it.next() {
                    tabs.push(Tab::diff(gitem_core::repo::DiffSource::Commit(f.clone()), None));
                }
            }
            "--inspect" => inspect = it.next().cloned(),
            "--palette" => palette = it.next().cloned(),
            "--diff-unstaged" => tabs.push(Tab::diff(gitem_core::repo::DiffSource::Unstaged, None)),
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|s| s.split_once('x')) {
                    size = [w.parse().unwrap_or(size[0]), h.parse().unwrap_or(size[1])];
                }
            }
            s if s.starts_with("gitem://") => {
                match gitem_core::forge::DeepLink::parse(s) {
                    Some(d) => {
                        link = Some(d);
                        link_text = Some(s.to_string());
                    }
                    None => {
                        eprintln!("Not a valid gitem link: {s}");
                        return 2;
                    }
                }
            }
            s if s.starts_with("--") => {
                eprintln!("Unknown option {s}\n\n{USAGE}");
                return 2;
            }
            p => paths.push(PathBuf::from(p)),
        }
    }
    let is_shot = shot.is_some();
    if is_shot {
        gitem_core::cred::turn_off_for_screenshots();
    }
    // Only an ordinary launch, and only when asked for. A screenshot has to draw for itself.
    let single_window = !is_shot && tabs.is_empty() && gitem_core::settings::Settings::load().single_window;
    // The copy this one takes over from lost its graphics device and is on its way out: it's not
    // one to hand a launch to.
    let restarted = !is_shot && gitem::crash::restarted_for_graphics();
    if single_window && !restarted {
        let mut handing: Vec<String> = paths.iter().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()).to_string_lossy().into_owned()).collect();
        handing.extend(link_text.iter().cloned());
        if gitem_core::instance::hand_off(&gitem_core::settings::config_dir(), &handing) {
            return 0;
        }
    }
    if !is_shot && let Some(exe) = app::running_program() {
        gitem_core::update::clean_up_after_update(&exe);
    }
    let storage = standalone::eframe_storage("app.ron", is_shot);
    let options = eframe::NativeOptions { viewport: gitem::chrome::viewport("gitem", size).with_min_inner_size([800.0, 500.0]), persist_window: !is_shot, persistence_path: storage.clone(), wgpu_options: gitem::chrome::wgpu_options(), ..Default::default() };
    let result = eframe::run_native(
        "gitem",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            gitem::macos::quit_through_close(cc);
            #[cfg(windows)]
            gitem::taskbar::keep_from_winit(cc);
            let mut a = app::GitemApp::new(&cc.egui_ctx, &paths);
            // A screenshot must leave the saved session as it found it.
            a.persist = a.persist && !is_shot;
            a.shot_tabs = tabs;
            a.shot_inspect = inspect;
            if is_shot {
                a.crash_reports.clear();
            } else {
                a.update_from_env_for_test();
            }
            if let Some(q) = &palette {
                a.open_palette_with(q);
            }
            if let Some(d) = link {
                a.apply_action(&cc.egui_ctx, gitem::action::Action::DeepLink(d));
            }
            if single_window {
                a.listen_for_launches(&cc.egui_ctx);
            }
            if restarted {
                a.apply_action(&cc.egui_ctx, gitem::action::Action::Toast(gitem::action::ToastKind::Note, "The graphics driver restarted, so gitem reopened.".to_string()));
            }
            a.shot = shot.map(|path| app::Shot { path, at: Instant::now(), taken: None, script: Vec::new() });
            Ok(Box::new(a))
        }),
    );
    standalone::forget_shot_storage(storage.as_deref(), is_shot);
    // An update was installed and the window closed for it: the new version takes over.
    if let Some(start) = app::RESTART_AS.lock().unwrap_or_else(|e| e.into_inner()).take()
        && let Err(e) = gitem_core::update::start_after_exit(&start)
    {
        eprintln!("gitem: couldn't start {}: {e}", start.display());
    }
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("gitem: {e}");
            // A driver that's being replaced can take a moment to be there again.
            if restarted {
                std::thread::sleep(std::time::Duration::from_secs(2));
                gitem::crash::restart_for_graphics();
            }
            1
        }
    }
}
