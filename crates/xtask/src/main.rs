//! Jobs for working on gitem, run as `cargo xtask <job>`. The alias is in `.cargo/config.toml`.
//!
//! No dependencies, so the first run costs a second and not a build of half the workspace.
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HELP: &str = "\
cargo xtask install [--dist] [--features LIST] [--to DIR]
    Build gitem and put it in ~/.local/bin. On Linux it also gets an entry in the
    applications menu, with its icon, under $XDG_DATA_HOME or ~/.local/share.

    --dist            build the `dist` profile: smaller, and much longer to build
    --features LIST   build with these features, for example `tree-sitter`
    --to DIR          install into DIR and not ~/.local/bin
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("install") => Install::parse(&args[1..]).and_then(|i| i.run()),
        None | Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("there's no job called `{other}`\n\n{HELP}")),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("xtask: {why}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, PartialEq)]
struct Install {
    profile: &'static str,
    features: Option<String>,
    to: Option<PathBuf>,
}

impl Install {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut install = Install { profile: "release", features: None, to: None };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().cloned().ok_or_else(|| format!("`{arg}` needs a value"));
            match arg.as_str() {
                "--dist" => install.profile = "dist",
                "--features" => install.features = Some(value()?),
                "--to" => install.to = Some(PathBuf::from(value()?)),
                other => return Err(format!("`install` doesn't take `{other}`\n\n{HELP}")),
            }
        }
        Ok(install)
    }

    fn run(self) -> Result<(), String> {
        let dir = match self.to {
            Some(dir) => dir,
            None => home().ok_or("couldn't find your home folder. Say where to install with `--to DIR`")?.join(".local").join("bin"),
        };
        let root = workspace();
        // The cargo that's running this, which may not be the first on PATH.
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut build = Command::new(&cargo);
        build.current_dir(&root).args(["build", "--package", "gitem", "--profile", self.profile]);
        if let Some(features) = &self.features {
            build.args(["--features", features]);
        }
        let status = build.status().map_err(|e| format!("couldn't run {}: {e}", Path::new(&cargo).display()))?;
        if !status.success() {
            return Err("the build failed, so nothing was installed".to_string());
        }

        let name = format!("gitem{}", std::env::consts::EXE_SUFFIX);
        let built = target_dir(&root).join(self.profile).join(&name);
        if !built.is_file() {
            return Err(format!("the build finished, but there's no {}. If cargo's config sets another target folder, set CARGO_TARGET_DIR to it", built.display()));
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
        let target = dir.join(&name);
        place(&built, &target)?;
        println!("Installed gitem {} at {}", env!("CARGO_PKG_VERSION"), target.display());
        if cfg!(target_os = "linux") {
            let data = data_dir(std::env::var_os("XDG_DATA_HOME"), home()).ok_or("couldn't find your home folder, so gitem has no menu entry. Set XDG_DATA_HOME to where it should go")?;
            // The menu starts gitem from a folder of its own choosing.
            let program = std::path::absolute(&target).map_err(|e| format!("couldn't find the full path of {}: {e}", target.display()))?;
            let entry = add_to_menu(&root.join("packaging").join("linux"), &data, &program)?;
            println!("Added it to the applications menu with {}", entry.display());
        }
        if !on_path(&dir, std::env::var_os("PATH").as_deref()) {
            println!("{} isn't on your PATH. Add it to run `gitem` from anywhere.", dir.display());
        }
        Ok(())
    }
}

fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|h| !h.as_os_str().is_empty())
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("xtask is in crates/xtask").to_path_buf()
}

/// Where the build this starts, from `root`, puts things. A target folder set in cargo's config
/// files isn't seen here.
fn target_dir(root: &Path) -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => root.join(dir),
        None => root.join("target"),
    }
}

/// The user's data folder, by the XDG rules: a relative `XDG_DATA_HOME` counts as none.
fn data_dir(xdg: Option<std::ffi::OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg.map(PathBuf::from).filter(|d| d.is_absolute()).or_else(|| Some(home?.join(".local").join("share")))
}

/// Puts the desktop entry and the icon from `from` into the data folder `data`, and returns where
/// the entry is. It starts `program` by its full path, as a desktop session's PATH often lacks
/// ~/.local/bin.
fn add_to_menu(from: &Path, data: &Path, program: &Path) -> Result<PathBuf, String> {
    let source = from.join("gitem.desktop");
    let text = std::fs::read_to_string(&source).map_err(|e| format!("couldn't read {}: {e}", source.display()))?;
    let text = desktop_entry(&text, program)?;

    let theme = data.join("icons").join("hicolor");
    let icons = theme.join("256x256").join("apps");
    let apps = data.join("applications");
    for dir in [&icons, &apps] {
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    }
    place(&from.join("gitem.png"), &icons.join("gitem.png"))?;
    // A newer date on the theme's folder is how desktops know to look for new icons. Without it the
    // icon still shows after the next login.
    let _ = std::fs::File::open(&theme).and_then(|d| d.set_modified(std::time::SystemTime::now()));

    let entry = apps.join("gitem.desktop");
    place_with(&entry, |staged| std::fs::write(staged, text))?;
    Ok(entry)
}

/// The desktop entry `text` with its `Exec=gitem` naming `program`.
fn desktop_entry(text: &str, program: &Path) -> Result<String, String> {
    let program = program.to_str().filter(|p| !p.contains(char::is_control)).ok_or_else(|| format!("a menu entry can't hold the path {}", program.display()))?;
    let mut quoted = String::from("\"");
    for c in program.chars() {
        match c {
            // Escaped once for the quotes, and that backslash again for the file.
            '"' | '`' | '$' => quoted.extend(["\\\\", c.encode_utf8(&mut [0; 4])]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    let mut found = false;
    let lines: Vec<String> = text
        .lines()
        .map(|line| match line.strip_prefix("Exec=gitem") {
            Some(rest) => {
                found = true;
                format!("Exec={quoted}{rest}\n")
            }
            None => format!("{line}\n"),
        })
        .collect();
    if found { Ok(lines.concat()) } else { Err("gitem.desktop has no `Exec=gitem` line".to_string()) }
}

/// Copies `built` to `target`, as `place_with` does.
fn place(built: &Path, target: &Path) -> Result<(), String> {
    place_with(target, |staged| std::fs::copy(built, staged).map(drop))
}

/// Puts what `write` makes at `target`. Either it's all done or `target` is as it was: the file is
/// made beside `target` and renamed into place, so a gitem started meanwhile never finds half a file.
fn place_with(target: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<(), String> {
    let staged = target.with_file_name(format!(".gitem-install-{}", std::process::id()));
    let placed = write(&staged).map_err(|e| format!("couldn't write {}: {e}", staged.display())).and_then(|()| swap(&staged, target));
    if placed.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    placed
}

/// Windows won't replace a running program but lets it be renamed, so there the old one is moved
/// aside first. The name is the one gitem's updater uses, so a running gitem's leftover is deleted
/// when gitem next starts.
fn swap(staged: &Path, target: &Path) -> Result<(), String> {
    if cfg!(windows) && target.exists() {
        let mut old = target.as_os_str().to_os_string();
        old.push(".old");
        let old = PathBuf::from(old);
        let _ = std::fs::remove_file(&old);
        std::fs::rename(target, &old).map_err(|e| format!("couldn't move the old {} out of the way: {e}. Close gitem and try again", target.display()))?;
        if let Err(e) = std::fs::rename(staged, target) {
            let _ = std::fs::rename(&old, target);
            return Err(format!("couldn't write {}: {e}", target.display()));
        }
        // Works when no gitem was running from it.
        let _ = std::fs::remove_file(&old);
        Ok(())
    } else {
        std::fs::rename(staged, target).map_err(|e| format!("couldn't write {}: {e}", target.display()))
    }
}

fn on_path(dir: &Path, path: Option<&std::ffi::OsStr>) -> bool {
    // Comparing as paths, a trailing separator makes no difference. Nor does the case, on Windows.
    let folded = |p: &Path| if cfg!(windows) { PathBuf::from(p.to_string_lossy().to_lowercase()) } else { p.to_path_buf() };
    let same = |a: &Path, b: &Path| folded(a) == folded(b);
    path.is_some_and(|path| std::env::split_paths(path).any(|p| same(&p, dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// A folder of this test's own under the temp folder, so nothing here goes near a real install.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gitem-xtask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn install_reads_its_options() {
        assert_eq!(Install::parse(&[]), Ok(Install { profile: "release", features: None, to: None }));
        let all = Install::parse(&args(&["--dist", "--features", "tree-sitter", "--to", "some/bin"])).unwrap();
        assert_eq!(all, Install { profile: "dist", features: Some("tree-sitter".to_string()), to: Some(PathBuf::from("some/bin")) });
        assert!(Install::parse(&args(&["--to"])).unwrap_err().contains("needs a value"));
        assert!(Install::parse(&args(&["--release"])).unwrap_err().contains("doesn't take `--release`"));
    }

    #[test]
    fn placing_makes_a_new_copy_and_replaces_an_old_one() {
        let dir = scratch("place");
        let (built, target) = (dir.join("built"), dir.join("bin").join("gitem"));
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        for version in ["one", "two"] {
            std::fs::write(&built, version).unwrap();
            place(&built, &target).unwrap();
            assert_eq!(std::fs::read_to_string(&target).unwrap(), version);
        }
        let left: Vec<_> = std::fs::read_dir(target.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["gitem"], "nothing staged or set aside is left behind");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_menu_entry_starts_the_installed_program() {
        let dir = scratch("menu");
        let from = workspace().join("packaging").join("linux");
        // Twice, as a second install replaces what the first one left.
        for program in ["/old/gitem", "/home/me/.local/bin/gitem"] {
            let entry = add_to_menu(&from, &dir, Path::new(program)).unwrap();
            assert_eq!(entry, dir.join("applications").join("gitem.desktop"));
            let text = std::fs::read_to_string(&entry).unwrap();
            assert!(text.lines().any(|l| l == format!("Exec=\"{program}\" %F")), "{text}");
            assert!(text.lines().any(|l| l == "Icon=gitem"), "{text}");
        }
        let icon = dir.join("icons/hicolor/256x256/apps/gitem.png");
        assert_eq!(std::fs::read(icon).unwrap(), std::fs::read(from.join("gitem.png")).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_menu_entry_escapes_the_path() {
        let entry = |p: &str| desktop_entry("Exec=gitem %F", Path::new(p));
        assert_eq!(entry("/my apps/100%/gitem").unwrap(), "Exec=\"/my apps/100%%/gitem\" %F\n");
        assert_eq!(entry(r"/a$b\c/gitem").unwrap(), "Exec=\"/a\\\\$b\\\\\\\\c/gitem\" %F\n");
        assert!(entry("/a\nb/gitem").is_err());
        assert!(desktop_entry("Exec=other", Path::new("/gitem")).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn the_data_folder_follows_the_xdg_rules() {
        let home = Some(PathBuf::from("/home/me"));
        assert_eq!(data_dir(Some("/data".into()), home.clone()), Some(PathBuf::from("/data")));
        for unset in [None, Some("".into()), Some("relative".into())] {
            assert_eq!(data_dir(unset, home.clone()), Some(PathBuf::from("/home/me/.local/share")));
        }
        assert_eq!(data_dir(None, None), None);
    }

    #[test]
    fn a_folder_missing_from_path_is_noticed() {
        let dir = scratch("path");
        let other = dir.join("other");
        let path = std::env::join_paths([other.clone(), dir.join("bin").join("")]).unwrap();
        assert!(on_path(&dir.join("bin"), Some(&path)), "a trailing separator is the same folder");
        assert!(on_path(&other, Some(&path)));
        assert!(!on_path(&dir, Some(&path)));
        assert!(!on_path(&dir, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
