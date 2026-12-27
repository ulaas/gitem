//! What the Folders page says about a repository, against real ones.
gitem_testenv::isolate!();

use std::path::{Path, PathBuf};

use gitem_core::GitExe;
use gitem_core::model::RepoOp;
use gitem_core::overview::Overview;

struct Fx {
    _dir: tempfile::TempDir,
    top: PathBuf,
    git: GitExe,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        Self { _dir: dir, top, git: GitExe::discover(None).unwrap() }
    }
    fn git(&self, at: &Path, args: &[&str]) {
        self.git.run(Some(at), args).unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    }
    fn repo(&self, name: &str) -> PathBuf {
        let p = self.top.join(name);
        std::fs::create_dir(&p).unwrap();
        self.git(&p, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "T"), ("user.email", "t@example.com"), ("core.autocrlf", "false")] {
            self.git(&p, &["config", k, v]);
        }
        p
    }
    fn commit(&self, at: &Path, file: &str, text: &str, msg: &str) {
        std::fs::write(at.join(file), text).unwrap();
        self.git(at, &["add", "-A"]);
        self.git(at, &["commit", "-q", "-m", msg]);
    }
    fn read(&self, at: &Path) -> Overview {
        Overview::read(self.git.clone(), at).unwrap()
    }
}

#[test]
fn a_new_repository_has_nothing_to_sync() {
    let f = Fx::new();
    let o = f.read(&f.repo("new"));
    assert_eq!((o.branch.as_deref(), o.branches.len(), o.is_dirty()), (Some("main"), 0, false));
    assert!(o.last_commit.is_none());
    assert!(o.cannot_fetch().is_some() && o.cannot_pull().is_some() && o.cannot_push().is_some());
}

#[test]
fn changes_branches_stashes_and_the_upstream_are_counted() {
    let f = Fx::new();
    f.git(&f.top, &["init", "-q", "--bare", "-b", "main", "r.git"]);
    let a = f.repo("a");
    f.commit(&a, "a.txt", "one\n", "first");
    f.git(&a, &["remote", "add", "origin", "../r.git"]);
    let o = f.read(&a);
    assert!(o.cannot_pull().unwrap().contains("no upstream") && o.cannot_push().is_none(), "it can be published");

    f.git(&a, &["push", "-q", "-u", "origin", "main"]);
    f.git(&a, &["branch", "side"]);
    f.commit(&a, "a.txt", "two\n", "second");
    std::fs::write(a.join("a.txt"), "stashed\n").unwrap();
    f.git(&a, &["stash", "push", "-q"]);
    std::fs::write(a.join("a.txt"), "staged\n").unwrap();
    f.git(&a, &["add", "a.txt"]);
    std::fs::write(a.join("a.txt"), "and changed since\n").unwrap();
    std::fs::write(a.join("new.txt"), "x\n").unwrap();
    let o = f.read(&a);
    assert_eq!((o.staged, o.unstaged, o.untracked, o.changed), (1, 1, 1, 2));
    assert_eq!((o.branches.len(), o.remote_branches, o.stashes), (2, 1, 1));
    assert_eq!((o.upstream.as_deref(), o.ahead, o.behind), (Some("origin/main"), 1, 0));
    assert_eq!(o.last_commit.as_ref().unwrap().0, "second");
    assert!(o.ready_to_push() && o.cannot_pull().is_none());

    f.git(&a, &["update-ref", "-d", "refs/remotes/origin/main"]);
    let o = f.read(&a);
    assert!(o.upstream_gone && o.cannot_pull().is_some() && !o.ready_to_push());
}

#[test]
fn a_detached_head_and_a_stopped_merge_say_why_not() {
    let f = Fx::new();
    let a = f.repo("a");
    f.commit(&a, "a.txt", "one\n", "first");
    f.git(&a, &["remote", "add", "origin", "https://example.invalid/r.git"]);
    f.git(&a, &["branch", "side"]);
    f.commit(&a, "a.txt", "ours\n", "ours");
    f.git(&a, &["switch", "-q", "side"]);
    f.commit(&a, "a.txt", "theirs\n", "theirs");
    let _ = f.git.run_raw(Some(&a), &["merge", "main"]);
    let o = f.read(&a);
    assert_eq!((o.op, o.conflicts), (RepoOp::Merge, 1));
    assert!(o.cannot_pull().is_some() && o.cannot_push().is_some() && o.cannot_change().is_some());
    assert!(o.cannot_fetch().is_none(), "a fetch touches nothing the merge needs");
    f.git(&a, &["merge", "--abort"]);
    f.git(&a, &["switch", "-q", "--detach"]);
    let o = f.read(&a);
    assert!(o.branch.is_none() && o.cannot_push().unwrap().contains("No branch"));
}
