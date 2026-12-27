//! One repository in a few words, for a page that shows many of them at once. Reading it changes
//! nothing and, like any read, runs nothing its config names: see [`crate::trust`].
use std::path::Path;

use crate::model::{FileStatus, Remote, RepoOp};
use crate::{GitExe, Repo, Result};

#[derive(Debug, Clone, Default)]
pub struct Overview {
    /// None with no branch checked out.
    pub branch: Option<String>,
    pub head_sha: String,
    pub upstream: Option<String>,
    /// The upstream is set, and its branch isn't on the remote any more.
    pub upstream_gone: bool,
    pub ahead: u32,
    pub behind: u32,
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicts: usize,
    /// Files with any change at all. One both staged and changed since counts once.
    pub changed: usize,
    pub op: RepoOp,
    /// Local branches, the latest commit first.
    pub branches: Vec<String>,
    pub remote_branches: usize,
    pub stashes: usize,
    pub remotes: Vec<Remote>,
    /// Subject and time of the checked-out branch's last commit.
    pub last_commit: Option<(String, i64)>,
    /// Its config names programs nobody has allowed, so nothing should be written here yet.
    pub restricted: bool,
}

impl Overview {
    pub fn read(git: GitExe, path: &Path) -> Result<Self> {
        let repo = Repo::open(git, path)?;
        let st = repo.status()?;
        let all = repo.branches()?;
        let current = all.iter().find(|b| b.is_current && !b.is_remote);
        Ok(Self {
            staged: st.entries.iter().filter(|e| e.is_staged()).count(),
            unstaged: st.entries.iter().filter(|e| e.is_unstaged() && e.worktree != FileStatus::Untracked).count(),
            untracked: st.entries.iter().filter(|e| e.worktree == FileStatus::Untracked).count(),
            conflicts: st.conflicts().count(),
            changed: st.entries.len(),
            upstream_gone: current.is_some_and(|b| b.upstream_gone),
            last_commit: current.map(|b| (b.subject.clone(), b.date)),
            branches: all.iter().filter(|b| !b.is_remote).map(|b| b.name.clone()).collect(),
            remote_branches: all.iter().filter(|b| b.is_remote).count(),
            stashes: repo.stashes()?.len(),
            remotes: repo.remotes()?,
            restricted: repo.trust.restricted(),
            branch: st.branch,
            head_sha: st.head_sha,
            upstream: st.upstream,
            ahead: st.ahead,
            behind: st.behind,
            op: st.op,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.changed > 0
    }

    /// An operation that a pull or push has to wait for. A bisect doesn't stop either.
    pub fn in_operation(&self) -> bool {
        !matches!(self.op, RepoOp::None | RepoOp::Bisect)
    }

    fn cannot_write(&self) -> Option<&'static str> {
        if self.restricted {
            Some("Its config names programs that you haven't said can run. Open it to decide.")
        } else if self.in_operation() {
            Some("Finish or abort what's going on in it first.")
        } else {
            None
        }
    }

    /// Why it can't be fetched, if it can't.
    pub fn cannot_fetch(&self) -> Option<&'static str> {
        if self.restricted {
            return self.cannot_write();
        }
        self.remotes.is_empty().then_some("It has no remote.")
    }

    pub fn cannot_pull(&self) -> Option<&'static str> {
        self.cannot_write().or(if self.remotes.is_empty() {
            Some("It has no remote.")
        } else if self.branch.is_none() {
            Some("No branch is checked out.")
        } else if self.upstream.is_none() {
            Some("The branch has no upstream to pull from. Publish it first.")
        } else if self.upstream_gone {
            Some("The upstream branch isn't on the remote any more.")
        } else {
            None
        })
    }

    /// The same for a push, which also publishes a branch that has no upstream.
    pub fn cannot_push(&self) -> Option<&'static str> {
        self.cannot_write().or(if self.remotes.is_empty() {
            Some("It has no remote.")
        } else if self.branch.is_none() {
            Some("No branch is checked out.")
        } else if self.head_sha.is_empty() {
            Some("There are no commits to push yet.")
        } else {
            None
        })
    }

    /// For anything that changes the branch or the files, such as a checkout or a stash.
    pub fn cannot_change(&self) -> Option<&'static str> {
        self.cannot_write()
    }

    /// Commits a plain push would send, with nothing to bring in first.
    pub fn ready_to_push(&self) -> bool {
        self.ahead > 0 && self.behind == 0 && self.upstream.is_some() && !self.upstream_gone && self.cannot_push().is_none()
    }
}
