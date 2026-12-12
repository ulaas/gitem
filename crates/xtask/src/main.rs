//! Jobs for working on gitem, run as `cargo xtask <job>`. The alias is in `.cargo/config.toml`.
//!
//! No dependencies, so the first run costs a second and not a build of half the workspace.
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HELP: &str = "\
cargo xtask install [--dist] [--features LIST] [--to DIR]
    Build gitem and put it in ~/.local/bin.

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
            None => std::env::home_dir().filter(|h| !h.as_os_str().is_empty()).ok_or("couldn't find your home folder. Say where to install with `--to DIR`")?.join(".local").join("bin"),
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
        if !on_path(&dir, std::env::var_os("PATH").as_deref()) {
            println!("{} isn't on your PATH. Add it to run `gitem` from anywhere.", dir.display());
        }
        Ok(())
    }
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

/// Copies `built` to `target`. Either it's all done or `target` is as it was: the copy is made
/// beside `target` and renamed into place, so a gitem started meanwhile never finds half a file.
fn place(built: &Path, target: &Path) -> Result<(), String> {
    let staged = target.with_file_name(format!(".gitem-install-{}", std::process::id()));
    std::fs::copy(built, &staged).map_err(|e| format!("couldn't copy to {}: {e}", staged.display()))?;
    let swapped = swap(&staged, target);
    if swapped.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    swapped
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
