//! LFS pointers are ordinary Git blobs, even on a machine without git-lfs.
//! Reading a pointer never runs a filter or contacts a remote.
use std::collections::HashSet;

use serde::Deserialize;

use crate::diff::{FileDiff, LineKind};
use crate::runner::RunOpts;
use crate::{Error, Repo, RepoStatus, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub oid: String,
    pub size: u64,
}

fn valid_oid(oid: &str) -> bool {
    oid.len() == 64 && oid.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn pointer(bytes: &[u8]) -> Option<Pointer> {
    if bytes.len() > 1024 || !bytes.starts_with(b"version ") {
        return None;
    }
    let mut lines = std::str::from_utf8(bytes).ok()?.lines();
    match lines.next()? {
        "version https://git-lfs.github.com/spec/v1" | "version https://hawser.github.com/spec/v1" => {}
        _ => return None,
    }
    let mut oid = lines.next()?;
    while oid.starts_with("ext-") {
        oid = lines.next()?;
    }
    let oid = oid.strip_prefix("oid sha256:")?;
    let size = lines.next()?.strip_prefix("size ")?;
    if !valid_oid(oid) || !size.bytes().all(|b| b.is_ascii_digit()) || lines.next().is_some() {
        return None;
    }
    Some(Pointer { oid: oid.to_owned(), size: size.parse().ok()? })
}

/// Reassemble the two sides, including unchanged lines, for a pointer diff.
/// Stop at the pointer limit even if an asset replaced a huge ordinary file.
pub fn diff_pointers(file: &FileDiff) -> [Option<Pointer>; 2] {
    let Some(first) = file.hunks.first() else { return [None, None] };
    [true, false].map(|old| {
        let start = if old { first.old_start } else { first.new_start };
        if start != 1 {
            return None;
        }
        let skip = if old { LineKind::Add } else { LineKind::Del };
        let mut text = String::new();
        for line in &first.lines {
            if line.kind == skip || line.kind == LineKind::NoNewline {
                continue;
            }
            if text.len() + line.text.len() >= 1024 || text.is_empty() && !line.text.starts_with("version ") {
                return None;
            }
            text.push_str(&line.text);
            text.push('\n');
        }
        pointer(text.as_bytes())
    })
}

/// A file can have its object cached locally while its working copy is still a pointer.
#[derive(Debug, Deserialize)]
pub struct Object {
    #[serde(rename = "name")]
    pub path: String,
    pub oid: String,
    pub size: Option<u64>,
    pub checkout: bool,
    pub downloaded: Option<bool>,
}

#[derive(Default, Debug)]
pub struct Changes {
    pub paths: HashSet<String>,
    pub warning: Option<&'static str>,
}

impl Repo {
    pub fn lfs_objects(&self) -> Result<Vec<Object>> {
        #[derive(Deserialize)]
        struct List {
            files: Option<Vec<Object>>,
        }
        let output = self.git.run_raw(Some(&self.root), &["lfs", "ls-files", "--json"])?;
        if output.ok() {
            let list: List =
                serde_json::from_slice(&output.stdout).map_err(|e| Error::Git(format!("Couldn't read the Git LFS file list. {e}")))?;
            return Ok(list.files.unwrap_or_default());
        }
        // Older versions only expose the working-copy marker, not cache state.
        if output.stderr.contains("unknown flag") || output.stderr.contains("unknown option") {
            return Ok(self
                .lfs_files()?
                .into_iter()
                .map(|f| Object { path: f.path, oid: f.oid, checkout: f.downloaded, downloaded: None, size: None })
                .collect());
        }
        Err(Error::Git(output.stderr.trim().to_string()))
    }

    /// Ask Git about attributes in one batch. This includes untracked files,
    /// nested attributes and overrides without guessing from the extension.
    pub fn lfs_changes(&self, status: &RepoStatus) -> Result<Changes> {
        let paths = self.lfs_paths(status.entries.iter().map(|e| e.path.as_str()))?;
        let warning = self.lfs_warning(&paths)?;
        Ok(Changes { paths, warning })
    }

    pub fn lfs_paths<'a>(&self, candidates: impl IntoIterator<Item = &'a str>) -> Result<HashSet<String>> {
        let mut names = Vec::new();
        for path in candidates {
            names.extend_from_slice(path.as_bytes());
            names.push(0);
        }
        if names.is_empty() {
            return Ok(HashSet::new());
        }
        let args = ["check-attr", "-z", "--stdin", "filter"].map(String::from);
        let opts = RunOpts { stdin: Some(names), ..Default::default() };
        let out = self.git.run_opts(Some(&self.root), &args, &opts, &mut |_| {})?.into_result()?;
        let mut fields = out.stdout.split(|&b| b == 0);
        let mut paths = HashSet::new();
        while let (Some(path), Some(_), Some(value)) = (fields.next(), fields.next(), fields.next()) {
            if value == b"lfs" {
                paths.insert(String::from_utf8_lossy(path).into_owned());
            }
        }
        Ok(paths)
    }

    fn lfs_warning(&self, paths: &HashSet<String>) -> Result<Option<&'static str>> {
        let warning = if paths.is_empty() {
            None
        } else if !self.git.run_raw(Some(&self.root), &["lfs", "version"])?.ok() {
            Some("Git LFS is unavailable. Install it before staging these files.")
        } else if !["filter.lfs.process", "filter.lfs.clean"]
            .iter()
            .any(|key| self.git.run_raw(Some(&self.root), &["config", "--get", key]).is_ok_and(|o| o.ok() && !o.text().trim().is_empty()))
        {
            Some("LFS filters are inactive. Staging may store the full file in Git. Configure LFS and re-stage these files.")
        } else {
            None
        };
        Ok(warning)
    }
}

pub fn is_lfs_error(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "git-lfs",
        "git lfs",
        "'lfs' is not a git command",
        "filter 'lfs'",
        "lfs smudge",
        "lfs objects",
        "remote missing object",
        "error downloading object",
        "should have been a pointer",
        "should have been pointers",
    ]
    .iter()
    .any(|s| t.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_pointer_only() {
        let oid = "a".repeat(64);
        let p = format!("version https://git-lfs.github.com/spec/v1\r\noid sha256:{oid}\r\nsize 34567890123\r\n");
        assert_eq!(pointer(p.as_bytes()), Some(Pointer { oid, size: 34567890123 }));
        for bad in [format!("{p}another line"), p.replace("aa", "zz"), p.replace("34567890123", "-2"), p.replace("sha256", "sha1")] {
            assert!(pointer(bad.as_bytes()).is_none());
        }
    }

    #[test]
    fn both_sides_of_pointer_diff_keep_their_size() {
        let patch = format!(
            "diff --git a/p b/p\n--- a/p\n+++ b/p\n@@ -1,3 +1,3 @@\n version https://git-lfs.github.com/spec/v1\n-oid sha256:{}\n-size 10\n+oid sha256:{}\n+size 20\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        let files = crate::diff::parse_unified(&patch);
        assert_eq!(diff_pointers(&files[0]).map(|p| p.unwrap().size), [10, 20]);
    }
}
