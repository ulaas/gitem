//! Command palette (Ctrl+P): every command, branch and file in one fuzzy list, as a
//! centred overlay. A first character narrows it: `>` commands, `@` branches, `/` files,
//! `:` commits. Commands needing input open the same forms as the rest of the UI.
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gitem_core::model::{Commit, LogQuery};
use gitem_core::ops;
use gitem_core::repo::DiffSource;
use gitem_core::util::{fuzzy_match, fuzzy_score};

use crate::action::{Action, Cx};
use crate::chrome::icon;
use crate::forms;
use crate::task::Task;
use crate::theme::Palette;
use crate::views::Tab;
use crate::widgets::prop;

type Run = Box<dyn FnOnce(&mut Cx)>;

pub struct Item {
    pub category: &'static str,
    pub label: String,
    pub detail: String,
    pub glyph: &'static str,
    pub chord: Option<&'static str>,
    /// Searched when the label doesn't match, such as a file's whole path.
    pub search: Option<String>,
    /// Remembered under Recent once used.
    pub record: bool,
    pub run: Run,
}

/// Icon, one-line description, and shortcut for a command.
fn meta(category: &str, label: &str) -> (&'static str, &'static str, Option<&'static str>) {
    match label {
        "Home" => (icon::HOUSE, "Overview and start work", None),
        "Graph" => (icon::GIT_FORK, "All branches and their history", Some("Ctrl+Shift+H")),
        "Changes" => (icon::GIT_DIFF, "Stage and commit", Some("Ctrl+Shift+G")),
        "Launchpad" => (icon::ROCKET_LAUNCH, "Pull requests and issues", None),
        "Folders" => (icon::FOLDERS, "Every repository in a folder: status, fetch, pull and push", None),
        "Search Commits" => (icon::MAGNIFYING_GLASS, "By message, author, file, or change", None),
        "Compare Refs" => (icon::ARROWS_LEFT_RIGHT, "What differs between two branches or tags", None),
        "Worktrees" => (icon::TREE_STRUCTURE, "Work on several branches at once", None),
        "Contributors" => (icon::USERS_THREE, "People and activity", None),
        "Reflog" => (icon::CLOCK_COUNTER_CLOCKWISE, "Recover lost work", None),
        "Rebase" => (icon::LIST_NUMBERS, "Reorder, squash, and edit commits", None),
        "Bisect" => (icon::BUG_BEETLE, "Find the commit that broke something", None),
        "Patches" => (icon::BANDAIDS, "Saved patches", None),
        "Composer" => (icon::STACK, "Split work into commits", None),
        "Git LFS" => (icon::WRENCH, "Large files, missing objects, tracking and locks", None),
        "Tools" => (icon::WRENCH, "Submodules, hooks, LFS, clean", None),
        "Config" => (icon::SLIDERS_HORIZONTAL, "Git's configuration values", None),
        "Credentials" => (icon::KEY, "Tokens and SSH keys", None),
        "Console" => (icon::TERMINAL_WINDOW, "Every git command gitem has run", None),
        "Settings" => (icon::GEAR_SIX, "Preferences", Some("Ctrl+,")),
        "Visual History" => (icon::CHART_SCATTER, "History of the repository, a folder, or a file", None),
        "Treemap" => (icon::SQUARES_FOUR, "Files by size or recent activity", None),
        "Health" => (icon::HEARTBEAT, "How well this repository is tuned", None),
        "Agent Sessions" => (icon::ROBOT, "Coding agents in these worktrees", None),
        "Review Changes" => (icon::LIST_CHECKS, "A checklist and notes for a change", None),
        "IDE Mode: Edit Files from the Files Tree" => (icon::CODE, "Switch IDE mode on or off", Some("Ctrl+Shift+E")),
        "Editor" => (icon::CODE, "Edit files of the working tree", None),
        "Editor: Save" => (icon::FLOPPY_DISK, "", Some("Ctrl+S")),
        "Editor: Find…" => (icon::MAGNIFYING_GLASS, "", Some("Ctrl+F")),
        "Editor: Replace…" => (icon::SWAP, "", Some("Ctrl+H")),
        "Editor: Go to Line…" => (icon::ARROW_LINE_DOWN, "", Some("Ctrl+G")),
        "Editor: Toggle Comment" => (icon::CHAT_TEXT, "", Some("Ctrl+/")),
        "Editor: Duplicate Lines" => (icon::COPY, "", Some("Shift+Alt+Down")),
        "Editor: Delete Lines" => (icon::BACKSPACE, "", None),
        "Editor: Join Lines" => (icon::ARROWS_IN_LINE_VERTICAL, "", Some("Ctrl+J")),
        "Editor: Select All Matches" => (icon::TEXT_AA, "", Some("Ctrl+F2")),
        "Editor: Fold" => (icon::CARET_RIGHT, "", Some("Ctrl+Shift+[")),
        "Editor: Unfold" => (icon::CARET_DOWN, "", Some("Ctrl+Shift+]")),
        "Editor: Fold All" => (icon::ARROWS_IN_SIMPLE, "", None),
        "Editor: Unfold All" => (icon::ARROWS_OUT_SIMPLE, "", None),
        "Editor: Trim Trailing Whitespace" => (icon::SCISSORS, "", None),
        "Find in Files" => (icon::FILE_SEARCH, "Search the text of every file, in the sidebar", Some("Ctrl+Shift+F")),
        "Find in Files in a Tab" => (icon::FILE_SEARCH, "The same search, in a tab of its own", None),
        "Editor: Go to Definition…" => (icon::LIST_BULLETS, "The functions, types and headings in this file", Some("Ctrl+Shift+O")),
        "Editor: Save All" => (icon::FLOPPY_DISK_BACK, "Every file with unsaved edits", None),
        "Editor: Word Wrap" => (icon::TEXT_INDENT, "Long lines go on over more rows, or scroll", Some("Alt+Z")),
        "Editor: Minimap" => (icon::SIDEBAR_SIMPLE, "The file in miniature beside the text", None),
        "Editor: Show Whitespace" => (icon::PARAGRAPH, "Dots for spaces and arrows for tabs", None),
        "Layout: Git" => (icon::GIT_FORK, "Overview, graph and changes in one pane", None),
        "Layout: IDE" => (icon::LAYOUT, "The editor above Changes and the Console, with the Files sidebar", None),
        "Layout: Save Current As…" => (icon::FLOPPY_DISK, "Keep this arrangement under a name", None),
        "Layout: Open Saved…" => (icon::LAYOUT, "An arrangement saved before", None),
        "Layout: Delete Saved…" => (icon::TRASH, "", None),
        "Fill the Window with This Pane" => (icon::CORNERS_OUT, "Or bring the layout back", Some("Ctrl+Shift+M")),
        "About gitem" => (icon::INFO, "Version and build", None),
        "Fetch…" => (icon::CLOUD_ARROW_DOWN, "Download commits from a remote", Some("Ctrl+Shift+J")),
        "Pull…" => (icon::ARROW_LINE_DOWN, "Bring upstream commits into this branch", Some("Ctrl+Shift+L")),
        "Push…" => (icon::ARROW_LINE_UP, "Send this branch's commits to a remote", Some("Ctrl+Shift+K")),
        "Create Branch…" => (icon::GIT_BRANCH, "", None),
        "Create Tag…" => (icon::TAG, "", None),
        "Stash…" => (icon::ARCHIVE, "Set your changes aside", None),
        "Stash Hunks…" => (icon::ARCHIVE, "Set aside only some of a file's changes", None),
        "Stage All" => (icon::CHECK_SQUARE, "", None),
        "Add Remote…" | "Add Remote, Checking the URL…" => (icon::CLOUD, "", None),
        "Add Worktree…" => (icon::TREE_STRUCTURE, "", None),
        "Add Submodule…" => (icon::PACKAGE, "", None),
        "Apply Patch…" | "Apply Copied Patch…" => (icon::BANDAIDS, "", None),
        "Merge a Branch…" => (icon::GIT_MERGE, "", None),
        "Rebase onto a Branch…" => (icon::LIST_NUMBERS, "", None),
        "Reset to a Ref…" | "Undo Last Commit" => (icon::ARROW_COUNTER_CLOCKWISE, "", None),
        "Commit Changes" => (icon::GIT_COMMIT, "Stage and commit", None),
        "Amend Last Commit's Message…" => (icon::GIT_COMMIT, "", None),
        "Blame a File…" => (icon::USER_FOCUS, "Who changed each line", None),
        "Delete a Branch…" => (icon::TRASH, "", None),
        "Change Theme…" => (icon::PALETTE, "", None),
        "Cherry-pick a Commit…" => (icon::GIT_COMMIT, "", None),
        "Clone Repository…" => (icon::DOWNLOAD_SIMPLE, "", None),
        "Open Folder…" => (icon::FOLDER_OPEN, "", Some("Ctrl+O")),
        "Scan for Repositories…" => (icon::FOLDER_OPEN, "Find the repositories in a folder", None),
        "Pull Requests I'm In" => (icon::ROCKET_LAUNCH, "Across the hosts your recent repositories use", None),
        "Initialize Repository…" => (icon::FOLDER_PLUS, "", None),
        "Copy Working Changes as Patch" | "Copy Repository Link" => (icon::COPY, "", None),
        "Publish Repository…" => (icon::CLOUD_ARROW_UP, "", None),
        "Open File from Remote Link…" => (icon::LINK, "", None),
        "Switch Open Tabs" => (icon::STACK, "Across all repositories", Some("Ctrl+Shift+T")),
        "Zen Mode (Hide Side Panels)" => (icon::CORNERS_OUT, "", Some("Ctrl+Shift+Z")),
        "Open Terminal Here" => (icon::TERMINAL_WINDOW, "", None),
        "Refresh" => (icon::ARROWS_CLOCKWISE, "Reload this repository", Some("F5")),
        _ => match category {
            "Show" => (icon::GIT_DIFF, "", None),
            "Remote" => (icon::GLOBE, "", None),
            _ => (icon::LIGHTNING, "", None),
        },
    }
}

fn item(category: &'static str, label: impl Into<String>, run: impl FnOnce(&mut Cx) + 'static) -> Item {
    let label = label.into();
    let (glyph, detail, chord) = meta(category, &label);
    Item { category, detail: detail.to_string(), glyph, chord, search: None, record: true, label, run: Box::new(run) }
}

/// All commands that don't depend on loaded lists.
pub fn commands() -> Vec<Item> {
    let mut v = Vec::new();
    macro_rules! view {
        ($label:expr, $tab:expr) => {
            v.push(item("View", $label, |cx| cx.open($tab)));
        };
    }
    view!("Home", Tab::home());
    view!("Graph", Tab::graph());
    view!("Changes", Tab::changes());
    view!("Launchpad", Tab::Launchpad(Box::default()));
    view!("Folders", Tab::Folders(Box::default()));
    view!("Search Commits", Tab::Search(Box::default()));
    view!("Compare Refs", Tab::Search(Box::new(crate::views::search::SearchView::compare("", ""))));
    view!("Worktrees", Tab::Worktrees(Box::default()));
    view!("Contributors", Tab::Contributors(Box::default()));
    view!("Reflog", Tab::Reflog(Box::default()));
    view!("Rebase", Tab::rebase(None));
    view!("Bisect", Tab::Bisect(Box::default()));
    view!("Patches", Tab::Patches(Box::default()));
    view!("Composer", Tab::Composer(Box::default()));
    view!("Git LFS", Tab::lfs());
    view!("Tools", Tab::Tools(Box::default()));
    view!("Config", Tab::Config(Box::default()));
    view!("Credentials", Tab::Credentials(Box::default()));
    view!("Console", Tab::Console(Box::default()));
    view!("Settings", Tab::Settings(Box::default()));
    view!("Visual History", Tab::visual(""));
    view!("Treemap", Tab::Treemap(Box::default()));
    view!("Health", Tab::Health(Box::default()));
    view!("Agent Sessions", Tab::Agents(Box::default()));
    view!("Review Changes", Tab::Review(Box::default()));

    v.push(item("View", "About gitem", |cx| cx.out.push(crate::action::Action::About)));

    v.push(item("Git", "Fetch…", |cx| {
        let r = cx.data.remotes().iter().map(|x| x.name.clone()).collect();
        cx.form(forms::fetch_form(r, cx.settings.prune_on_fetch));
    }));
    v.push(item("Git", "Pull…", |cx| cx.form(forms::pull_form())));
    v.push(item("Git", "Push…", |cx| {
        let r = cx.data.remotes().iter().map(|x| x.name.clone()).collect();
        let has = cx.status().is_some_and(|s| s.upstream.is_some());
        cx.form(forms::push_form_guarding(cx.current_branch(), r, has, cx.settings.confirm_destructive, cx.data.base_branch()));
    }));
    v.push(item("Git", "Create Branch…", |cx| cx.form(forms::new_branch(None))));
    v.push(item("Git", "Create Tag…", |cx| cx.form(forms::new_tag(None))));
    v.push(item("Git", "Stash…", |cx| cx.form(forms::stash_form(Vec::new()))));
    v.push(item("Git", "Stash Hunks…", |cx| cx.open(Tab::StashHunks(Box::default()))));
    v.push(item("Git", "Stage All", |cx| cx.run(ops::stage_all())));
    v.push(item("Git", "Add Remote…", |cx| cx.form(forms::add_remote())));
    v.push(item("Git", "Add Worktree…", |cx| cx.form(forms::add_worktree(cx.repo, cx.data.ref_names(), None))));
    v.push(item("Git", "Add Submodule…", |cx| cx.form(forms::add_submodule())));
    v.push(item("Git", "Apply Patch…", |cx| cx.form(forms::apply_patch_form())));
    v.push(item("Git", "Merge a Branch…", |cx| {
        let refs = cx.data.ref_names();
        cx.form(pick_ref("Merge which ref?", refs, forms::merge_form));
    }));
    v.push(item("Git", "Rebase onto a Branch…", |cx| {
        let refs = cx.data.ref_names();
        cx.form(pick_ref("Rebase onto which ref?", refs, forms::rebase_form));
    }));
    v.push(item("Git", "Reset to a Ref…", |cx| {
        let refs = cx.data.ref_names();
        cx.form(pick_ref("Reset to which ref?", refs, forms::reset_form));
    }));
    v.push(item("Git", "Cherry-pick a Commit…", |cx| {
        let refs = cx.data.ref_names();
        cx.form(pick_ref("Cherry-pick which commit?", refs, |r| forms::cherry_pick_form(vec![r])));
    }));
    v.push(item("Git", "Clone Repository…", |cx| cx.form(forms::clone_form())));
    v.push(item("Git", "Initialize Repository…", |cx| cx.form(forms::init_form())));
    v.push(item("Show", "Staged Diff", |cx| cx.diff(DiffSource::Staged, None)));
    v.push(item("Show", "Unstaged Diff", |cx| cx.diff(DiffSource::Unstaged, None)));
    v.push(item("Show", "All Changes vs HEAD", |cx| cx.diff(DiffSource::WorkingVsHead, None)));
    v.push(item("Git", "Undo Last Commit", crate::menus::undo_commit));
    v.push(item("Git", "Undo Last Action", |cx| cx.out.push(Action::UndoLast)));
    v.push(item("Git", "Clean Up Branches…", |cx| cx.open(Tab::Prune(Box::default()))));
    v.push(item("Git", "Commit Changes", |cx| cx.open(Tab::changes())));
    v.push(item("Git", "Amend Last Commit's Message…", |cx| {
        let repo = cx.repo.clone();
        cx.out.push(Action::Later(Box::new(move || {
            let message = repo.commit("HEAD").map_err(|e| e.to_string())?.message();
            Ok(crate::action::Later::Form(Box::new(move || {
                forms::FormDialog::new("Amend the last commit's message", "Save").multiline("message", "Message", &message).on_submit(|v| {
                    let m = v.opt("message").ok_or("A message is required.")?;
                    Ok(vec![Action::Run(ops::reword_head(&m))])
                })
            })))
        })));
    }));
    v.push(item("Git", "Blame a File…", |cx| {
        let repo = cx.repo.clone();
        cx.out.push(Action::Later(Box::new(move || {
            let files = repo.tracked_files(None).map_err(|e| e.to_string())?;
            Ok(crate::action::Later::Form(Box::new(move || {
                forms::FormDialog::new("Blame a file", "Open").pick("file", "File", files, "").on_submit(|v| {
                    let f = v.opt("file").ok_or("Choose a file.")?;
                    Ok(vec![Action::OpenTab(Tab::file(&f, None, None))])
                })
            })))
        })));
    }));
    v.push(item("Git", "Delete a Branch…", |cx| {
        let current = cx.current_branch();
        let names: Vec<String> = cx.data.local_branches().filter(|b| Some(&b.name) != current.as_ref()).map(|b| b.name.clone()).collect();
        cx.form(forms::FormDialog::new("Delete a branch", "Next").pick("name", "Branch", names, "").on_submit(|v| {
            let n = v.opt("name").ok_or("Choose a branch.")?;
            Ok(vec![Action::Confirm { title: "Delete branch".to_string(), body: format!("Delete {n}? This fails if it has unmerged commits."), label: "Delete".to_string(), op: ops::branch_delete(&n, false) }])
        }));
    }));
    v.push(item("Git", "Revert a Commit…", |cx| {
        let refs = cx.data.ref_names();
        cx.form(pick_ref("Revert which commit?", refs, |r| forms::revert_form(r, false)));
    }));
    v.push(item("Git", "Cherry-pick a Range…", |cx| {
        cx.form(forms::FormDialog::new("Cherry-pick a range", "Next").text("from", "After this commit", "").text("to", "Up to and including", "HEAD").on_submit(|v| {
            let (from, to) = (v.opt("from").ok_or("Say where the range starts.")?, v.opt("to").ok_or("Say where the range ends.")?);
            Ok(vec![Action::Form(forms::cherry_pick_form(vec![format!("{from}..{to}")]))])
        }));
    }));
    for (label, verb, pop, drop) in [("Apply a Stash…", "Apply", false, false), ("Pop a Stash…", "Pop", true, false), ("Drop a Stash…", "Drop", false, true)] {
        v.push(item("Git", label, move |cx| {
            let list: Vec<(String, String)> = cx.data.stashes().iter().map(|s| (format!("{}: {}", s.selector, s.message), s.sha.clone())).collect();
            if list.is_empty() {
                cx.note("There are no stashes.");
                return;
            }
            let names = list.iter().map(|x| x.0.clone()).collect();
            cx.form(forms::FormDialog::new(format!("{verb} a stash"), verb).pick("s", "Stash", names, "").on_submit(move |v| {
                let chosen = v.opt("s").ok_or("Choose a stash.")?;
                let (name, sha) = list.iter().find(|x| x.0 == chosen).ok_or("Choose a stash from the list.")?;
                let sel = name.split(':').next().unwrap_or_default();
                let op = if drop { ops::stash_drop(sel) } else if gitem_core::hunkstash::is_hunk_stash(name) { gitem_core::hunkstash::apply(sel, pop) } else { ops::stash_apply(sel, pop, false) };
                let op = ops::only_if_stash_is(op, sel, sha);
                Ok(vec![if drop { Action::Confirm { title: "Drop stash".to_string(), body: format!("Drop {name}? The toolbar's Undo can restore it straight afterwards."), label: "Drop".to_string(), op } } else { Action::Run(op) }])
            }));
        }));
    }
    v.push(item("Git", "Delete a Tag…", |cx| {
        let names: Vec<String> = cx.data.tags().iter().map(|t| t.name.clone()).collect();
        cx.form(forms::FormDialog::new("Delete a tag", "Next").pick("name", "Tag", names, "").on_submit(|v| {
            let n = v.opt("name").ok_or("Choose a tag.")?;
            Ok(vec![Action::Confirm { title: "Delete tag".to_string(), body: format!("Delete tag {n} from this repository?"), label: "Delete".to_string(), op: ops::tag_delete(&n) }])
        }));
    }));
    v.push(item("Git", "Push a Tag…", |cx| {
        let (names, remotes): (Vec<String>, Vec<String>) = (cx.data.tags().iter().map(|t| t.name.clone()).collect(), cx.data.remote_names());
        let default = cx.data.forge_remote.clone().unwrap_or_else(|| "origin".to_string());
        cx.form(forms::FormDialog::new("Push a tag", "Next").pick("name", "Tag", names, "").on_submit(move |v| {
            let n = v.opt("name").ok_or("Choose a tag.")?;
            Ok(vec![Action::Form(forms::tag_push_form(n, remotes.clone(), default.clone()))])
        }));
    }));
    v.push(item("Git", "Push All Tags…", |cx| {
        let default = cx.data.forge_remote.clone().unwrap_or_else(|| "origin".to_string());
        cx.form(forms::tags_push_all_form(cx.data.remote_names(), default));
    }));
    v.push(item("Git", "Rename a Branch…", |cx| {
        let names: Vec<String> = cx.data.local_branches().map(|b| b.name.clone()).collect();
        cx.form(forms::FormDialog::new("Rename a branch", "Next").pick("name", "Branch", names, "").on_submit(|v| {
            let n = v.opt("name").ok_or("Choose a branch.")?;
            Ok(vec![Action::Form(forms::rename_branch(n))])
        }));
    }));
    v.push(item("Git", "Remove a Worktree…", |cx| {
        let names: Vec<String> = cx.data.worktrees().iter().filter(|w| !w.is_main && !w.is_current).map(|w| w.path.clone()).collect();
        if names.is_empty() {
            cx.note("There's no other worktree to remove from here.");
            return;
        }
        cx.form(forms::FormDialog::new("Remove a worktree", "Next").pick("path", "Worktree", names, "").on_submit(|v| {
            let p = v.opt("path").ok_or("Choose a worktree.")?;
            Ok(vec![Action::Confirm { title: "Remove worktree".to_string(), body: format!("Remove the worktree at {p}?"), label: "Remove".to_string(), op: ops::worktree_remove(&p, false) }])
        }));
    }));
    v.push(item("Git", "Fetch the Full History", |cx| cx.run(ops::unshallow())));
    v.push(item("View", "Find in Files", |cx| cx.out.push(Action::FindInFiles { text: None, folder: None })));
    view!("Find in Files in a Tab", Tab::Grep(Box::new(crate::views::find::FindView::looking_for("", None))));
    v.push(item("App", "Open Folder…", |cx| cx.out.push(Action::PickFolder)));
    v.push(item("Git", "Scan for Repositories…", |cx| cx.form(forms::scan_form())));
    v.push(item("App", "Change Theme…", |cx| {
        use gitem_core::settings::ThemeChoice;
        let names: Vec<&str> = ThemeChoice::ALL.iter().map(|t| t.name()).collect();
        let at = ThemeChoice::ALL.iter().position(|t| *t == cx.settings.theme).unwrap_or(0);
        cx.form(forms::FormDialog::new("Change theme", "Use").choice("theme", "Theme", &names, at).on_submit(|v| {
            let chosen = v.text("theme");
            let theme = ThemeChoice::ALL.into_iter().find(|t| t.name() == chosen).ok_or("Choose a theme.")?;
            Ok(vec![Action::Settings(Box::new(move |s| s.theme = theme))])
        }));
    }));
    v.push(item("Git", "Apply Copied Patch…", |cx| cx.form(apply_copied_patch_form())));
    v.push(item("Git", "Copy Working Changes as Patch", |cx| {
        let repo = cx.repo.clone();
        cx.out.push(Action::Later(Box::new(move || repo.patch_text(&DiffSource::WorkingVsHead).map(crate::action::Later::Copy).map_err(|e| e.to_string()))));
    }));
    v.push(item("Git", "Publish Repository…", |cx| {
        let branch = cx.current_branch().unwrap_or_else(|| "main".to_string());
        cx.form(forms::FormDialog::new("Publish repository", "Publish").text("name", "Remote name", "origin").text("url", "URL", "").on_submit(move |v| {
            let u = v.opt("url").ok_or("A URL is required.")?;
            Ok(vec![Action::Run(ops::publish_repository(&v.text("name"), &u, &branch))])
        }));
    }));
    v.push(item("Git", "Add Remote, Checking the URL…", |cx| {
        cx.form(forms::FormDialog::new("Add remote", "Add").text("name", "Name", "origin").text("url", "URL", "").on_submit(|v| {
            let u = v.opt("url").ok_or("A URL is required.")?;
            Ok(vec![Action::Run(ops::remote_add_checked(&v.text("name"), &u))])
        }));
    }));
    v.push(item("Show", "Open Directory Compare…", |cx| {
        cx.form(forms::FormDialog::new("Directory compare", "Open").text("a", "From", "HEAD~1").text("b", "To", "HEAD").on_submit(|v| {
            // Outside the queue: it lasts for as long as the tool stays open.
            Ok(vec![Action::RunDetached(ops::difftool_dir(&v.text("a"), &v.text("b")))])
        }));
    }));
    v.push(item("Remote", "Open Repository on Remote", |cx| match cx.forge().map(|f| f.web_url()) {
        Some(u) => cx.url(u),
        None => cx.note("No hosting provider among the remotes."),
    }));
    v.push(item("Remote", "Copy Repository Link", |cx| match cx.forge().map(|f| f.web_url()) {
        Some(u) => cx.copy(u),
        None => cx.note("No hosting provider among the remotes."),
    }));
    v.push(item("Remote", "Open Current Branch on Remote", |cx| {
        let Some(b) = cx.current_branch() else {
            cx.note("HEAD is detached, so there's no current branch to open.");
            return;
        };
        match cx.forge().map(|f| f.branch_url(&b)) {
            Some(u) => cx.url(u),
            None => cx.note("No hosting provider among the remotes."),
        }
    }));
    v.push(item("Remote", "Open File from Remote Link…", |cx| {
        cx.form(forms::FormDialog::new("Open file from a link", "Open").text("url", "Link to a file on GitHub, GitLab, and so on", "").on_submit(|v| {
            let u = v.text("url");
            let (rev, path, line) = gitem_core::forge::parse_file_url(u.trim()).ok_or("That doesn't look like a link to a file.")?;
            Ok(vec![Action::OpenTab(Tab::file(&path, Some(rev), line))])
        }));
    }));
    v.push(item("App", "Switch Open Tabs", |cx| cx.out.push(Action::OpenTabSwitcher)));
    v.push(item("App", "Zen Mode (Hide Side Panels)", |cx| cx.out.push(Action::ToggleZen)));
    v.push(item("View", "IDE Mode: Edit Files from the Files Tree", |cx| cx.out.push(Action::Settings(Box::new(|s| s.ide_mode = !s.ide_mode)))));
    v.push(item("View", "Editor", |cx| cx.open(Tab::Editor(Box::default()))));
    v.push(item("Editor", "Editor: Save", |cx| cx.out.push(Action::Editor(crate::editor::Request::Save))));
    v.push(item("Editor", "Editor: Find…", |cx| cx.out.push(Action::Editor(crate::editor::Request::Find))));
    v.push(item("Editor", "Editor: Replace…", |cx| cx.out.push(Action::Editor(crate::editor::Request::Replace))));
    v.push(item("Editor", "Editor: Go to Line…", |cx| cx.out.push(Action::Editor(crate::editor::Request::GoToLine))));
    v.push(item("Editor", "Editor: Toggle Comment", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::ToggleComment)))));
    v.push(item("Editor", "Editor: Duplicate Lines", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::DuplicateLines)))));
    v.push(item("Editor", "Editor: Delete Lines", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::DeleteLines)))));
    v.push(item("Editor", "Editor: Join Lines", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::JoinLines)))));
    v.push(item("Editor", "Editor: Select All Matches", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::SelectAllMatches)))));
    v.push(item("Editor", "Editor: Fold", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::Fold)))));
    v.push(item("Editor", "Editor: Unfold", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::Unfold)))));
    v.push(item("Editor", "Editor: Fold All", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::FoldAll)))));
    v.push(item("Editor", "Editor: Unfold All", |cx| cx.out.push(Action::Editor(crate::editor::Request::Run(crate::editor::Cmd::UnfoldAll)))));
    v.push(item("Editor", "Editor: Trim Trailing Whitespace", |cx| cx.out.push(Action::Editor(crate::editor::Request::TrimTrailing))));
    v.push(item("Editor", "Editor: Go to Definition…", |cx| cx.out.push(Action::Editor(crate::editor::Request::Outline))));
    v.push(item("Editor", "Editor: Save All", |cx| cx.out.push(Action::SaveAll)));
    v.push(item("Editor", "Editor: Word Wrap", |cx| cx.out.push(Action::Settings(Box::new(|s| s.editor_word_wrap = !s.editor_word_wrap)))));
    v.push(item("Editor", "Editor: Minimap", |cx| cx.out.push(Action::Settings(Box::new(|s| s.editor_minimap = !s.editor_minimap)))));
    v.push(item("Editor", "Editor: Show Whitespace", |cx| cx.out.push(Action::Settings(Box::new(|s| s.editor_show_whitespace = !s.editor_show_whitespace)))));
    v.push(item("View", "Layout: Git", |cx| cx.out.push(Action::Layout(crate::layouts::Preset::Git))));
    v.push(item("View", "Layout: IDE", |cx| cx.out.push(Action::Layout(crate::layouts::Preset::Ide))));
    v.push(item("View", "Layout: Save Current As…", |cx| {
        cx.form(forms::FormDialog::new("Save this layout", "Save").text("name", "Name", "").on_submit(|v| {
            let name = v.text("name").trim().to_string();
            if name.is_empty() {
                return Err("Give it a name.".into());
            }
            Ok(vec![Action::SaveLayout(name)])
        }));
    }));
    v.push(item("View", "Layout: Open Saved…", |cx| {
        let names: Vec<String> = cx.settings.dock_layouts.keys().cloned().collect();
        if names.is_empty() {
            return cx.note("No layouts are saved yet. Layout: Save Current As… keeps one.");
        }
        let first = names[0].clone();
        cx.form(forms::FormDialog::new("Open a saved layout", "Open").pick("name", "Layout", names, &first).on_submit(|v| Ok(vec![Action::Layout(crate::layouts::Preset::Saved(v.text("name").to_string()))])));
    }));
    v.push(item("View", "Layout: Delete Saved…", |cx| {
        let names: Vec<String> = cx.settings.dock_layouts.keys().cloned().collect();
        if names.is_empty() {
            return cx.note("No layouts are saved.");
        }
        let first = names[0].clone();
        cx.form(forms::FormDialog::new("Delete a saved layout", "Delete").pick("name", "Layout", names, &first).on_submit(|v| {
            let name = v.text("name").to_string();
            Ok(vec![Action::Settings(Box::new(move |s| {
                s.dock_layouts.remove(&name);
            }))])
        }));
    }));
    v.push(item("View", "Fill the Window with This Pane", |cx| cx.out.push(Action::Dock { key: String::new(), op: crate::layouts::DockOp::Zoom })));
    v.push(item("App", "Open Terminal Here", |cx| cx.out.push(Action::OpenTerminal(cx.repo.root.clone(), None))));
    v.push(item("App", "Refresh", |cx| cx.out.push(Action::Refresh)));
    v
}

/// With the branch model on: Start and Finish for each kind. Off, none of these exist.
fn branch_model_commands() -> Vec<Item> {
    use gitem_core::branchmodel::Kind;
    let mut v = Vec::new();
    for kind in Kind::ALL {
        let mut start = item("Git", format!("Start {}…", kind.title()), move |cx| cx.form(forms::start_branch(&cx.settings.branch_model, kind, cx.data)));
        start.glyph = icon::GIT_BRANCH;
        v.push(start);
        let mut finish = item("Git", format!("Finish {}…", kind.title()), move |cx| cx.form(forms::finish_branch(&cx.settings.branch_model, kind, cx.data, cx.status(), cx.current_branch().and_then(|b| cx.settings.branch_model.kind_of(&b)).filter(|(k, _)| *k == kind).map(|(_, n)| n))));
        finish.glyph = icon::GIT_MERGE;
        v.push(finish);
    }
    v
}

/// Commands that need no repository. Each of these does with none just what it does with one.
const WORKS_WITHOUT_REPO: [&str; 9] = ["Folders", "Open Folder…", "Clone Repository…", "Initialize Repository…", "Scan for Repositories…", "Settings", "Credentials", "Change Theme…", "About gitem"];

/// What the palette offers with no repository open: only what works there, and nothing that
/// reads one. Without git, only what's about the app.
pub fn commands_without_repo<'a>(has_git: bool, recent_repos: impl IntoIterator<Item = &'a String>) -> Vec<Item> {
    let mut v: Vec<Item> = commands().into_iter().filter(|i| WORKS_WITHOUT_REPO.contains(&i.label.as_str())).collect();
    v.push(item("View", "Pull Requests I'm In", |cx| cx.open(Tab::Launchpad(Box::default()))));
    if !has_git {
        v.retain(|i| i.category != "Git" && i.label != "Open Folder…" && i.label != "Folders");
        return v;
    }
    for path in recent_repos.into_iter() {
        let target = path.clone();
        let name = path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path);
        let mut it = item("Open recent", name, move |cx| cx.out.push(Action::OpenRepo(target.into())));
        (it.glyph, it.detail, it.search, it.record) = (icon::FOLDER_OPEN, crate::widgets::shown_path(path), Some(path.clone()), false);
        v.push(it);
    }
    v
}

/// Whitespace is the patch's own, and a blank context line at the end is a line of it,
/// so nothing is trimmed. A patch only has to end in a newline.
pub fn apply_copied_patch_form() -> forms::FormDialog {
    forms::FormDialog::new("Apply copied patch", "Apply").multiline("patch", "Paste the patch", "").check("three", "Three-way merge on failure", true).on_submit(|v| {
        let mut t = v.text("patch");
        if t.trim().is_empty() {
            return Err("Paste a patch first.".to_string());
        }
        if !t.ends_with('\n') {
            t.push('\n');
        }
        Ok(vec![Action::Run(ops::apply_patch_text(&t, v.on("three")))])
    })
}

fn pick_ref(title: &str, refs: Vec<String>, then: fn(String) -> forms::FormDialog) -> forms::FormDialog {
    forms::FormDialog::new(title, "Next").pick("r", "Branch, tag or SHA", refs, "").on_submit(move |v| {
        let r = v.opt("r").ok_or("Choose a ref.")?;
        Ok(vec![Action::Form(then(r))])
    })
}

/// What the palette lists, chosen by the first character typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    All,
    Commands,
    Branches,
    Files,
    Commits,
    Tabs,
}

impl Mode {
    /// The modes with a prefix, in the footer's order.
    const PREFIXED: [(Mode, char, &'static str); 5] = [(Mode::Tabs, '~', "tabs"), (Mode::Commands, '>', "commands"), (Mode::Branches, '@', "branches"), (Mode::Files, '/', "files"), (Mode::Commits, ':', "commits")];

    /// Splits typed text into its mode and what's being searched for.
    pub fn parse(text: &str) -> (Mode, &str) {
        let trimmed = text.trim_start();
        for (mode, prefix, _) in Self::PREFIXED {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                return (mode, rest.trim());
            }
        }
        (Mode::All, trimmed.trim_end())
    }

    fn glyph(self) -> &'static str {
        match self {
            Mode::All => icon::MAGNIFYING_GLASS,
            Mode::Commands => icon::COMMAND,
            Mode::Branches => icon::GIT_BRANCH,
            Mode::Files => icon::FILE,
            Mode::Tabs => icon::STACK,
            Mode::Commits => icon::GIT_COMMIT,
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Mode::All => "Search commands, branches, and files",
            Mode::Commands => "Run a command",
            Mode::Branches => "Check out a branch",
            Mode::Files => "Open a file",
            Mode::Tabs => "Switch tabs across open repositories",
            Mode::Commits => "Find a commit by message, author, or SHA",
        }
    }

    fn chip(self) -> Option<&'static str> {
        match self {
            Mode::All => None,
            Mode::Commands => Some("Commands"),
            Mode::Branches => Some("Branches"),
            Mode::Files => Some("Files"),
            Mode::Tabs => Some("Tabs"),
            Mode::Commits => Some("Commits"),
        }
    }
}

const ROW_H: f32 = 44.0;
const HEADER_H: f32 = 26.0;
const INPUT_H: f32 = 54.0;
const FOOTER_H: f32 = 36.0;
const MAX_LIST_H: f32 = 430.0;
const MAX_RESULTS: usize = 200;
const MAX_RECENT: usize = 6;
const RECENT: &str = "Recent";
/// Sections in the order they appear before anything is typed.
const SECTIONS: [&str; 12] = [RECENT, "Open recent", "View", "Editor", "Git", "Show", "Remote", "App", "Check out", "Check out remote", "Open file", "Commit"];

fn section_title(section: &str) -> &str {
    match section {
        "View" => "Views",
        "Show" => "Compare",
        "Check out" => "Check out a branch",
        "Check out remote" => "Remote branches",
        "Open file" => "Files",
        "Commit" => "Commits",
        other => other,
    }
}

fn section_tint(section: &str, p: &Palette) -> Color32 {
    match section {
        "View" | "Check out" => p.series[0],
        "Git" => p.series[2],
        "Show" | "Remote" | "Check out remote" => p.series[6],
        "Open file" => p.series[3],
        "Commit" => p.series[1],
        _ => p.dim,
    }
}

/// One line of results, with the characters to emphasize.
struct Hit {
    item: Item,
    hl: Vec<u32>,
    section: &'static str,
}

/// Ranks items for a query. With nothing typed they're grouped by section, with
/// recently used commands first. Otherwise the best match wins.
fn rank(items: Vec<Item>, q: &str, recent: &[String]) -> Vec<Hit> {
    let order = |s: &str| SECTIONS.iter().position(|x| *x == s).unwrap_or(SECTIONS.len());
    if q.is_empty() {
        let mut hits: Vec<(usize, usize, Hit)> = items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let used = if item.record { recent.iter().position(|r| *r == item.label) } else { None };
                let section = if used.is_some() { RECENT } else { item.category };
                (order(section), used.unwrap_or(i), Hit { item, hl: Vec::new(), section })
            })
            .collect();
        hits.sort_by_key(|x| (x.0, x.1));
        return hits.into_iter().map(|x| x.2).take(MAX_RESULTS).collect();
    }
    let mut hits: Vec<(i32, Hit)> = items
        .into_iter()
        .filter_map(|item| {
            let on_label = fuzzy_match(q, &item.label);
            let (score, hl) = match on_label {
                Some(m) => m,
                None => {
                    let other = item.search.clone().unwrap_or_else(|| format!("{} {}", item.category, item.label));
                    (fuzzy_match(q, &other)?.0 - 5, Vec::new())
                }
            };
            let boost = if item.record && recent.contains(&item.label) { 8 } else { 0 };
            let penalty = if item.category == "Open file" { 5 } else { 0 };
            let section = item.category;
            Some((score + boost - penalty, Hit { item, hl, section }))
        })
        .collect();
    hits.sort_by_key(|x| std::cmp::Reverse(x.0));
    hits.into_iter().map(|x| x.1).take(MAX_RESULTS).collect()
}

/// A label with the matched characters picked out, cut to fit.
fn highlighted(text: &str, hl: &[u32], color: Color32, accent: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let normal = TextFormat { font_id: prop(13.5), color, ..Default::default() };
    let strong = TextFormat { font_id: prop(13.5), color: accent, underline: Stroke::new(1.0, accent), ..Default::default() };
    let mut run = String::new();
    let mut lit = false;
    for (i, ch) in text.chars().enumerate() {
        let h = hl.binary_search(&(i as u32)).is_ok();
        if h != lit && !run.is_empty() {
            job.append(&run, 0.0, if lit { strong.clone() } else { normal.clone() });
            run.clear();
        }
        lit = h;
        run.push(ch);
    }
    if !run.is_empty() {
        job.append(&run, 0.0, if lit { strong } else { normal });
    }
    job
}

/// Key caps right-aligned at `right`. Returns the left edge.
fn paint_keys(ui: &Ui, keys: &str, right: f32, cy: f32, p: &Palette) -> f32 {
    let mut x = right;
    for key in keys.split('+').rev() {
        let g = ui.painter().layout_no_wrap(key.to_string(), prop(11.0), p.dim);
        let w = (g.size().x + 10.0).max(20.0);
        let r = Rect::from_min_size(pos2(x - w, cy - 10.0), vec2(w, 20.0));
        ui.painter().rect_filled(r.translate(vec2(0.0, 1.0)), 5.0, p.button_border);
        ui.painter().rect(r, 5.0, p.button, Stroke::new(1.0, p.button_border), StrokeKind::Inside);
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, p.dim);
        x = r.left() - 3.0;
    }
    x
}

fn keys_width(ui: &Ui, keys: &str) -> f32 {
    keys.split('+').map(|k| (ui.painter().layout_no_wrap(k.to_string(), prop(11.0), Color32::WHITE).size().x + 10.0).max(20.0) + 3.0).sum()
}

fn divider(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, p.border);
}

/// The query, then the generations of the refs, status, and file and commit lists.
type RankKey = (String, u64, u64, u64);

#[derive(Default)]
pub struct PaletteState {
    pub query: String,
    pub selected: usize,
    files: Task<Vec<String>>,
    file_hits: Vec<String>,
    hits_for: Option<String>,
    commits: Task<Vec<Commit>>,
    commits_gen: Option<u64>,
    started: bool,
    just_opened: bool,
    cursor_to_end: bool,
    scroll_to_selected: bool,
    opened_at: Option<f64>,
    pointer_at_open: Option<egui::Pos2>,
    /// The ranked list, and what it was worked out from.
    ranked: Option<(RankKey, Vec<Hit>)>,
    /// Bumped when the file or commit list arrives.
    data_gen: u64,
    /// With no repository open: whether git was found. The app says, each frame.
    pub outside: Option<bool>,
    tabs: Vec<OpenTab>,
}

#[derive(PartialEq)]
pub(crate) struct OpenTab {
    pub root: std::path::PathBuf,
    pub key: String,
    pub title: String,
    pub detail: String,
    pub glyph: &'static str,
}

impl PaletteState {
    pub fn new() -> Self {
        Self { just_opened: true, ..Default::default() }
    }

    /// Opens with text already typed, for screenshots.
    pub fn with_query(query: &str) -> Self {
        Self { query: query.to_string(), cursor_to_end: true, ..Self::new() }
    }

    pub(crate) fn sync_tabs(&mut self, repos: &[crate::app::RepoTab], active: usize) {
        if Mode::parse(&self.query).0 != Mode::Tabs {
            return;
        }
        let mut tabs = Vec::new();
        for r in repos.iter().skip(active).chain(repos.iter().take(active)) {
            let repo = r.repo.name();
            for t in r.all_tabs() {
                let detail = match t {
                    Tab::Editor(e) if !e.path.is_empty() => format!("{repo} · {}", e.path),
                    Tab::File(f) => format!("{repo} · {}", f.path),
                    _ => format!("{repo} · {}", crate::widgets::shown_path(&r.repo.root.to_string_lossy())),
                };
                tabs.push(OpenTab { root: r.repo.root.clone(), key: t.key(), title: t.title(), detail, glyph: crate::chrome::tab_glyph(t) });
            }
        }
        if tabs != self.tabs {
            self.tabs = tabs;
            self.data_gen += 1;
        }
    }

    fn collect(&mut self, ctx: &egui::Context, cx: &mut Cx, mode: Mode, q: &str) -> Vec<Item> {
        // Nothing below may run: it would read whatever folder gitem was started in.
        if let Some(has_git) = self.outside {
            return if matches!(mode, Mode::All | Mode::Commands) { commands_without_repo(has_git, cx.settings.repository_shortcuts()) } else { Vec::new() };
        }
        if mode == Mode::Tabs {
            return self.tabs.iter().map(|tab| {
                let (root, key) = (tab.root.clone(), tab.key.clone());
                let mut it = item("Open tabs", &tab.title, move |cx| cx.out.push(Action::FocusTab { root, key }));
                it.glyph = tab.glyph;
                it.detail = tab.detail.clone();
                it.search = Some(format!("{} {}", tab.detail, tab.title));
                it.record = false;
                it
            }).collect();
        }
        let mut items = Vec::new();
        if matches!(mode, Mode::All | Mode::Commands) {
            items = commands();
            if cx.settings.branch_model.enabled {
                items.extend(branch_model_commands());
            }
        }
        if matches!(mode, Mode::All | Mode::Branches) {
            let current = cx.current_branch();
            for b in cx.data.local_branches() {
                if Some(&b.name) != current.as_ref() {
                    let n = b.name.clone();
                    let track = match (b.ahead, b.behind) {
                        (0, 0) => String::new(),
                        (a, 0) => format!("\u{E08E}{a}  "),
                        (0, x) => format!("\u{E03E}{x}  "),
                        (a, x) => format!("\u{E08E}{a} \u{E03E}{x}  "),
                    };
                    let mut it = item("Check out", b.name.clone(), move |cx| cx.run(ops::checkout(&n)));
                    (it.glyph, it.detail, it.record) = (icon::GIT_BRANCH, format!("{track}{}", b.subject), false);
                    items.push(it);
                }
            }
            for b in cx.data.remote_branches() {
                let n = b.name.clone();
                let mut it = item("Check out remote", b.name.clone(), move |cx| {
                    // With a local branch of that name, that's the one meant. Git would refuse.
                    cx.run(cx.data.check_out_remote(&n));
                });
                (it.glyph, it.detail, it.record) = (icon::CLOUD, b.subject.clone(), false);
                items.push(it);
            }
        }
        if matches!(mode, Mode::All | Mode::Files) {
            if !self.started {
                self.started = true;
                // `status` has the untracked ones already, and looking for them again would
                // be the slow part.
                let untracked: Vec<String> = cx.status().map(|s| s.entries.iter().filter(|e| e.worktree == gitem_core::FileStatus::Untracked).map(|e| e.path.clone()).collect()).unwrap_or_default();
                self.files.spawn_git(ctx, cx.repo, move |r| {
                    r.tracked_files(None).map(|mut files| {
                        files.extend(untracked);
                        files
                    })
                });
            }
            // Repositories can hold many thousands of files: only rescan on a new query.
            let key = format!("{mode:?} {q}");
            if self.hits_for.as_deref() != Some(&key) && self.files.get().is_some() {
                self.hits_for = Some(key);
                self.file_hits.clear();
                if let Some(files) = self.files.get().filter(|_| mode == Mode::Files || !q.is_empty()) {
                    let mut scored: Vec<(i32, &String)> = files.iter().filter_map(|f| fuzzy_score(q, f).map(|s| (s, f))).collect();
                    scored.sort_by_key(|x| std::cmp::Reverse(x.0));
                    self.file_hits = scored.into_iter().take(60).map(|x| x.1.clone()).collect();
                }
            }
            for f in &self.file_hits {
                let path = f.clone();
                let (dir, name) = f.rsplit_once('/').unwrap_or(("", f));
                let mut it = item("Open file", name, move |cx| cx.open(if cx.settings.ide_mode { Tab::editor(&path, None, true) } else { Tab::file(&path, None, None) }));
                (it.glyph, it.detail, it.search, it.record) = (icon::FILE, dir.to_string(), Some(f.clone()), false);
                items.push(it);
            }
        }
        if mode == Mode::Commits {
            if self.commits_gen != Some(cx.data.refs_gen) {
                self.commits_gen = Some(cx.data.refs_gen);
                let r = cx.repo.clone();
                self.commits.spawn(ctx, move || r.log(&LogQuery { revs: vec!["HEAD".into()], limit: 2000, ..Default::default() }));
            }
            for c in self.commits.get().into_iter().flatten() {
                let sha = c.sha.clone();
                let mut it = item("Commit", c.subject.clone(), move |cx| cx.inspect(&sha));
                let when = crate::widgets::time_label(c.commit_time, cx.settings.date_relative);
                it.detail = format!("{}, {}, {when}", c.short(), c.author_name);
                it.search = Some(format!("{} {} {}", c.subject, c.sha, c.author_name));
                (it.glyph, it.record) = (icon::GIT_COMMIT, false);
                items.push(it);
            }
        }
        items
    }

    /// Draws the palette. Returns true when it should close.
    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx) -> bool {
        let p = cx.pal.clone();
        if self.files.poll() | self.commits.poll() {
            self.data_gen += 1;
        }
        let now = ctx.input(|i| i.time);
        let t = ((now - *self.opened_at.get_or_insert(now)) / 0.14).clamp(0.0, 1.0) as f32;
        let ease = if cx.settings.reduce_motion { 1.0 } else { 1.0 - (1.0 - t).powi(3) };
        if !cx.settings.reduce_motion && t < 1.0 {
            ctx.request_repaint();
        }

        // Keys first, before the text field sees them.
        let (mut down, mut up, mut page_down, mut page_up, mut enter, mut esc) = (false, false, false, false, false, false);
        ctx.input_mut(|i| {
            use egui::{Key, Modifiers as M};
            esc = i.consume_key(M::NONE, Key::Escape);
            down = i.consume_key(M::NONE, Key::ArrowDown) || i.consume_key(M::CTRL, Key::J) || i.consume_key(M::CTRL, Key::N);
            up = i.consume_key(M::NONE, Key::ArrowUp) || i.consume_key(M::CTRL, Key::K);
            page_down = i.consume_key(M::NONE, Key::PageDown);
            page_up = i.consume_key(M::NONE, Key::PageUp);
            enter = i.consume_key(M::NONE, Key::Enter);
            // Focus stays in the search box.
            i.consume_key(M::NONE, Key::Tab);
            i.consume_key(M::SHIFT, Key::Tab);
        });
        if esc {
            return true;
        }

        let text = self.query.clone();
        let (mode, q) = Mode::parse(&text);
        let key = (text.clone(), cx.data.refs_gen, cx.data.status_gen, self.data_gen);
        let mut hits = match self.ranked.take() {
            Some((k, hits)) if k == key => hits,
            _ => {
                let items = self.collect(ctx, cx, mode, q);
                rank(items, q, &cx.settings.palette_recent)
            }
        };
        let n = hits.len();
        const PAGE: usize = 8;
        self.selected = self.selected.min(n.saturating_sub(1));
        if n > 0 {
            if down {
                self.selected = (self.selected + 1) % n;
            }
            if up {
                self.selected = (self.selected + n - 1) % n;
            }
            if page_down {
                self.selected = (self.selected + PAGE).min(n - 1);
            }
            if page_up {
                self.selected = self.selected.saturating_sub(PAGE);
            }
        }
        self.scroll_to_selected |= down || up || page_down || page_up;
        let mut chosen = enter.then_some(self.selected);

        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(320.0, 660.0);
        let top = (screen.height() * 0.11).clamp(24.0, 110.0) - 8.0 * (1.0 - ease);
        let id = egui::Id::unique("gitem-palette");
        let frame = egui::Frame::new().fill(p.panel).stroke(Stroke::new(1.0, p.button_border)).corner_radius(12).shadow(egui::Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha(if p.dark { 150 } else { 60 }) });
        let backdrop = Color32::from_black_alpha(((if p.dark { 130.0 } else { 70.0 }) * ease) as u8);
        let resp = egui::Modal::new(id).area(egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top))).frame(frame).backdrop_color(backdrop).show(ctx, |ui| {
            ui.set_width(width);
            ui.set_opacity(ease);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            self.input_row(ui, mode, width, &p);
            divider(ui, &p);
            self.list(ui, &hits, q, mode, width, &p, &mut chosen);
            divider(ui, &p);
            self.footer(ui, mode, width, &p);
        });
        if self.query != text {
            self.selected = 0;
            self.scroll_to_selected = true;
        }
        if self.query == text && chosen.is_none_or(|i| i >= hits.len()) {
            self.ranked = Some((key, hits));
            return resp.backdrop_response.clicked();
        }
        if let Some(i) = chosen
            && i < hits.len()
        {
            let hit = hits.swap_remove(i);
            if hit.item.record {
                let label = hit.item.label.clone();
                cx.out.push(Action::Settings(Box::new(move |s| {
                    s.palette_recent.retain(|x| *x != label);
                    s.palette_recent.insert(0, label);
                    s.palette_recent.truncate(MAX_RECENT);
                })));
            }
            (hit.item.run)(cx);
            return true;
        }
        resp.backdrop_response.clicked()
    }

    fn input_row(&mut self, ui: &mut Ui, mode: Mode, width: f32, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, INPUT_H), Sense::hover());
        let y = rect.center().y;
        ui.painter().text(pos2(rect.left() + 27.0, y), Align2::CENTER_CENTER, mode.glyph(), prop(19.0), p.accent);
        let mut x = rect.left() + 48.0;
        if let Some(label) = mode.chip() {
            let g = ui.painter().layout_no_wrap(label.to_string(), prop(11.5), p.accent);
            let chip = Rect::from_min_size(pos2(x, y - 11.0), vec2(g.size().x + 16.0, 22.0));
            ui.painter().rect_filled(chip, 11.0, p.accent.gamma_multiply(0.18));
            ui.painter().galley(pos2(chip.left() + 8.0, y - g.size().y / 2.0), g, p.accent);
            x = chip.right() + 8.0;
        }
        let esc_left = paint_keys(ui, "Esc", rect.right() - 16.0, y, p);
        let edit = Rect::from_min_max(pos2(x, rect.top() + 8.0), pos2(esc_left - 10.0, rect.bottom() - 8.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let out = egui::TextEdit::singleline(&mut self.query).id(egui::Id::unique("gitem-palette-input")).frame(egui::Frame::NONE).font(prop(16.0)).text_color(p.text).hint_text(RichText::new(if self.outside.is_some() && mode == Mode::All { "Open, clone or scan repositories, or change settings" } else { mode.placeholder() }).color(p.faint).size(15.0)).desired_width(edit.width()).margin(egui::Margin::symmetric(0, 4)).show(&mut child);
        if self.just_opened || !out.response.has_focus() {
            self.just_opened = false;
            out.response.request_focus();
        }
        if std::mem::take(&mut self.cursor_to_end) {
            let mut state = out.state.clone();
            let end = egui::text::CCursor::new(self.query.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), out.response.id);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn list(&mut self, ui: &mut Ui, hits: &[Hit], q: &str, mode: Mode, width: f32, p: &Palette, chosen: &mut Option<usize>) {
        if hits.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 120.0), Sense::hover());
            let (title, hint) = match mode {
                Mode::Tabs | Mode::Branches | Mode::Files | Mode::Commits if self.outside.is_some() => ("No repository is open", "Open or clone one first, and this finds what's in it."),
                Mode::Commits if self.commits.busy() => ("Loading commits…", ""),
                Mode::Files if self.files.busy() => ("Loading files…", ""),
                _ => ("No matches", "Check the spelling, or try fewer letters."),
            };
            ui.painter().text(rect.center() - vec2(0.0, 22.0), Align2::CENTER_CENTER, icon::MAGNIFYING_GLASS, prop(24.0), p.faint);
            ui.painter().text(rect.center() + vec2(0.0, 8.0), Align2::CENTER_CENTER, title, prop(13.0), p.dim);
            ui.painter().text(rect.center() + vec2(0.0, 27.0), Align2::CENTER_CENTER, hint, prop(11.5), p.faint);
            return;
        }
        let flat = !q.is_empty();
        let mut total = 8.0 + if flat { HEADER_H } else { 0.0 };
        let mut last = None;
        for h in hits {
            if !flat && last != Some(h.section) {
                total += HEADER_H;
                last = Some(h.section);
            }
            total += ROW_H;
        }
        let height = total.min(MAX_LIST_H);
        // Hover only selects once the pointer moves, not because the palette opened under it.
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let moved = match (self.pointer_at_open, pointer) {
            (None, Some(at)) => {
                self.pointer_at_open = Some(at);
                false
            }
            (Some(a), Some(b)) => a.distance(b) > 3.0,
            _ => false,
        };
        let scroll_to = std::mem::take(&mut self.scroll_to_selected);
        let selected = self.selected;
        let mut hovered = None;
        let header = |ui: &mut Ui, title: &str| {
            let (r, _) = ui.allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
            ui.painter().text(pos2(r.left() + 20.0, r.bottom() - 6.0), Align2::LEFT_BOTTOM, title, prop(11.5), p.faint);
        };
        egui::ScrollArea::vertical().id_salt("palette-results").max_height(height).min_scrolled_height(height).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(width);
            ui.add_space(4.0);
            if flat {
                header(ui, "Best matches");
            }
            let mut last = None;
            for (i, h) in hits.iter().enumerate() {
                if !flat && last != Some(h.section) {
                    header(ui, section_title(h.section));
                    last = Some(h.section);
                }
                let (outer, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == selected, h.item.label.as_str()));
                if scroll_to && i == selected {
                    ui.scroll_to_rect(outer.expand2(vec2(0.0, 6.0)), None);
                }
                if moved && resp.hovered() && i != selected {
                    hovered = Some(i);
                }
                if resp.clicked() {
                    *chosen = Some(i);
                }
                if !ui.is_rect_visible(outer) {
                    continue;
                }
                let r = outer.shrink2(vec2(8.0, 2.0));
                if i == selected {
                    ui.painter().rect_filled(r, 8.0, p.accent.gamma_multiply(0.2));
                    ui.painter().rect_filled(Rect::from_min_size(pos2(r.left(), r.center().y - 9.0), vec2(3.0, 18.0)), 2.0, p.accent);
                }
                row(ui, &h.item, &h.hl, flat, i == selected, r, p);
            }
            ui.add_space(4.0);
        });
        if let Some(i) = hovered {
            self.selected = i;
        }
    }

    fn footer(&mut self, ui: &mut Ui, mode: Mode, width: f32, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, FOOTER_H), Sense::hover());
        ui.painter().rect_filled(rect, egui::CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 }, p.panel2);
        let y = rect.center().y;
        let mut x = rect.left() + 16.0;
        for (keys, label) in [("\u{E08E}+\u{E03E}", "Move"), ("Enter", "Run")] {
            let w = keys_width(ui, keys);
            paint_keys(ui, keys, x + w, y, p);
            x += w + 3.0;
            let g = ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, label, prop(11.5), p.faint);
            x = g.right() + 12.0;
        }
        let mut right = rect.right() - 10.0;
        for (m, prefix, legend) in Mode::PREFIXED.iter().rev() {
            let label = format!("{prefix} {legend}");
            let g = ui.painter().layout_no_wrap(label.clone(), prop(11.5), p.dim);
            let r = Rect::from_min_size(pos2(right - g.size().x - 14.0, y - 11.0), vec2(g.size().x + 14.0, 22.0));
            if r.left() < x {
                break;
            }
            let resp = ui.interact(r, ui.scope_id().with(("palette-mode", *prefix)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = mode == *m;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label.as_str()));
            if on {
                ui.painter().rect_filled(r, 11.0, p.accent.gamma_multiply(0.18));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 11.0, p.hover);
            }
            ui.painter().rect_stroke(r, 11.0, Stroke::new(1.0, if on { p.accent } else { p.border }), StrokeKind::Inside);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, &label, prop(11.5), if on { p.accent } else { p.dim });
            if resp.clicked() {
                let (_, q) = Mode::parse(&self.query);
                self.query = if on { q.to_string() } else { format!("{prefix}{q}") };
                self.cursor_to_end = true;
            }
            right = r.left() - 5.0;
        }
    }
}

fn row(ui: &Ui, it: &Item, hl: &[u32], show_section: bool, selected: bool, r: Rect, p: &Palette) {
    let tint = section_tint(it.category, p);
    let tile = Rect::from_center_size(pos2(r.left() + 25.0, r.center().y), vec2(28.0, 28.0));
    ui.painter().rect_filled(tile, 7.0, tint.gamma_multiply(0.18));
    ui.painter().text(tile.center(), Align2::CENTER_CENTER, it.glyph, prop(16.0), tint);
    let mut right = r.right() - 12.0;
    if let Some(keys) = it.chord {
        right = paint_keys(ui, keys, right, r.center().y, p) - 6.0;
    }
    if show_section {
        let g = ui.painter().layout_no_wrap(section_title(it.category).to_string(), prop(11.0), p.faint);
        let at = pos2(right - g.size().x, r.center().y - g.size().y / 2.0);
        right = at.x - 10.0;
        ui.painter().galley(at, g, p.faint);
    }
    let left = tile.right() + 12.0;
    let width = (right - left).max(40.0);
    let color = if selected { p.text } else { p.text.gamma_multiply(0.92) };
    let title = ui.painter().layout_job(highlighted(&it.label, hl, color, p.accent, width));
    let has_detail = !it.detail.is_empty();
    let y = if has_detail { r.center().y - 9.0 } else { r.center().y };
    ui.painter().galley(pos2(left, y - title.size().y / 2.0), title, color);
    if has_detail {
        let job = LayoutJob { wrap: egui::text::TextWrapping::truncate_at_width(width), ..LayoutJob::simple_singleline(it.detail.clone(), prop(11.5), p.faint) };
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(left, r.center().y + 9.0 - g.size().y / 2.0), g, p.faint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.item.label.as_str()).collect()
    }

    #[test]
    fn prefixes_choose_the_mode() {
        assert_eq!(Mode::parse("fetch"), (Mode::All, "fetch"));
        assert_eq!(Mode::parse(">  fetch "), (Mode::Commands, "fetch"));
        assert_eq!(Mode::parse("@main"), (Mode::Branches, "main"));
        assert_eq!(Mode::parse("/src/a.rs"), (Mode::Files, "src/a.rs"));
        assert_eq!(Mode::parse("~ readme"), (Mode::Tabs, "readme"));
        assert_eq!(Mode::parse(":fix"), (Mode::Commits, "fix"));
        assert_eq!(Mode::parse(""), (Mode::All, ""));
    }

    #[test]
    fn with_nothing_typed_recent_commands_lead_in_the_order_used() {
        let recent = vec!["Bisect".to_string(), "Reflog".to_string()];
        let hits = rank(commands(), "", &recent);
        assert_eq!(labels(&hits)[..2], ["Bisect", "Reflog"]);
        assert_eq!(hits[0].section, RECENT);
        assert_eq!(hits[2].section, "View");
        assert_eq!(hits.iter().filter(|h| h.item.label == "Bisect").count(), 1);
    }

    #[test]
    fn sections_stay_together_even_when_commands_are_listed_apart() {
        let hits = rank(commands(), "", &[]);
        let mut seen: Vec<&str> = Vec::new();
        for h in &hits {
            if seen.last() != Some(&h.section) {
                assert!(!seen.contains(&h.section), "{} appears twice", h.section);
                seen.push(h.section);
            }
        }
    }

    #[test]
    fn typing_ranks_and_highlights_the_label() {
        let hits = rank(commands(), "reflog", &[]);
        assert_eq!(hits[0].item.label, "Reflog");
        assert_eq!(hits[0].hl, (0..6).collect::<Vec<u32>>());
        assert!(rank(commands(), "zzzzqq", &[]).is_empty());
    }

    #[test]
    fn a_recently_used_command_wins_a_close_match() {
        let plain = rank(commands(), "push", &[]);
        assert_eq!(plain[0].item.label, "Push…");
        let hits = rank(commands(), "re", &["Reset to a Ref…".to_string()]);
        assert!(labels(&hits).iter().position(|l| *l == "Reset to a Ref…").unwrap() < labels(&plain).len());
    }

    #[test]
    fn with_no_repository_only_what_works_there_is_offered() {
        let labels = |has_git: bool, recent: &[String]| commands_without_repo(has_git, recent).into_iter().map(|i| i.label).collect::<Vec<_>>();
        let all = labels(true, &["C:/work/alpha/".to_string(), "/srv/beta".to_string()]);
        for want in ["Open Folder…", "Folders", "Clone Repository…", "Scan for Repositories…", "Settings", "Pull Requests I'm In", "alpha", "beta"] {
            assert!(all.iter().any(|l| l == want), "{want} in {all:?}");
        }
        for not in ["Graph", "Changes", "Fetch…", "Stage All", "Delete a Branch…", "Refresh", "Open Terminal Here"] {
            assert!(!all.iter().any(|l| l == not), "{not}");
        }
        // Each name on the list has to be a command still, or it would quietly stop being offered.
        let every: Vec<String> = commands().into_iter().map(|i| i.label).collect();
        for name in WORKS_WITHOUT_REPO {
            assert!(every.iter().any(|l| l == name), "{name}");
        }
        let gitless = labels(false, &["C:/work/alpha".to_string()]);
        assert!(gitless.iter().any(|l| l == "Settings"));
        for not in ["Clone Repository…", "Open Folder…", "Folders", "alpha"] {
            assert!(!gitless.iter().any(|l| l == not), "{not}");
        }
    }

    #[test]
    fn commands_know_their_shortcuts_and_have_icons() {
        let all = commands();
        let by = |l: &str| all.iter().find(|i| i.label == l).unwrap();
        assert_eq!(by("Graph").chord, Some("Ctrl+Shift+H"));
        assert_eq!(by("Changes").chord, Some("Ctrl+Shift+G"));
        assert_eq!(by("Refresh").chord, Some("F5"));
        assert!(all.iter().all(|i| !i.glyph.is_empty()));
    }
}
