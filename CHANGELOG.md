# Changelog

## Unreleased

Fixed:

- On Windows, the window no longer freezes for good when a taskbar starts (Explorer restarting, or a window manager with its own tray) while another program moves the window.

## 0.12.0 (2026-12-27)

- **Folders**: add a folder that holds repositories and see them all on one page, with none of them open. Each row has the branch, its upstream, commits to push and pull, how many branches there are, and what's changed. Fetch, pull, push or publish from the row; its menu checks out or makes a branch, stashes, and opens a terminal. **Fetch all**, **Pull all** (fast-forward only) and **Push all** go through those shown. It's on the rail, in the palette, in the **+** menu and on the start page.

Fixed:

- **Check for updates** works again where the settings file had no address to ask: the buttons were greyed out and the daily check never ran, though the switch was on. A copy with this problem can't find this release by itself. Install it by hand, or put `https://api.github.com/repos/ulaas/gitem/releases/latest` in Settings, Workflow, **Where to ask**.

## 0.11.1 (2026-12-21)

- Updated dependencies to their latest versions; TLS now uses `aws-lc-rs`.

## 0.11.0 (2026-12-17)

- Group changed files by kind: Rust, C and C++, Web, Python, Docs, Build and CI and more. The stack button beside a list's filter turns it on and orders the groups by name, most files first or fewest first. It works in **Changes**, in a commit's files in Details and in the file list beside a diff, and one choice covers all three.
- In **Changes** a group's heading stages or unstages everything in it, and a click closes it. With the tree on, each group has a tree of its own.
- The graph's search finds commits by hash: four or more hex characters match every loaded commit whose hash starts with them. The match that Next and Previous are on is outlined.
- A closed folder in the Changes tree offers Discard, as an open one does.

## 0.10.3 (2026-12-16)

Fixed:

- Find in a diff or a file stays on the match it was at when the view is read again, as it is whenever files change on disk. It went back to the first match and scrolled there.

## 0.10.2 (2026-12-16)

- Each command in the **Console** is a card: a strip down its edge says whether it worked, the time it took is on the right, and git's output is in monospace on its own block. Output longer than 12 lines is folded behind **Show all**.
- Git's progress meters are kept at their last reading in the Console, in place of hundreds of "Counting objects" lines.

Fixed:

- A long message in the status bar is cut short instead of running under the branch and counts on its right.

## 0.10.1 (2026-12-15)

Fixed:

- The incoming and outgoing counts beside a branch in the sidebar show their arrows. They were squares.
- The close buttons in the editor's bars, the swap button in Compare, the drag handle in an interactive rebase, and the three dots on folded and hidden lines are built-in icons. They came from a system font, and would have been squares on a machine without it.

## 0.10.0 (2026-12-13)

- Put the commit details under the view with **Settings → Details under the view**. The panel runs across the bottom, with the commit on the left and its changed files beside it, and stays on screen in a narrow window.

## 0.9.0 (2026-12-13)

### Git LFS

- See which assets are checked out, cached or missing in **Tools → Git LFS**. Search by path or object ID, fetch objects, restore cached content offline or pull a single file.
- Choose to leave LFS placeholders in place when cloning. Changes checks tracking rules and warns when filters are unavailable. Previews of new LFS assets of 8 MiB or more wait until you request them.
- Inspect pointer sizes and object IDs in file history and diffs. The editor keeps placeholders read-only, and the merge tool offers whole versions when pointers conflict.

### Navigation and review

- Pin and filter repositories on the start page. Press **Ctrl+Shift+T** to switch between tabs across open repositories, or search Settings by keyword.
- Search files and diffs with case matching and regular expressions. Use **F3** and **Shift+F3** to move between matches.
- Stage or unstage files matching a filter, jump to the next unresolved conflict, and filter reviews to show only unreviewed files.
- Filter the Git console by repository or failed commands and copy commands or output from the context menu.

### Interface and performance

- Updated the dark theme, graph navigation and minimap, file annotations, editor toolbar and empty views.
- Reduced repeated work when displaying large histories, diffs, merge results and pull requests. Diff refreshes keep the selected file when the list changes.

## 0.8.10 (2026-12-03)

Fixed:

- When the graphics driver is updated or reset while gitem is open, gitem starts again and reopens its folders, with a note saying why. Before, it closed saying it had hit a bug. A commit message being written comes back as before; unsaved text in an editor tab doesn't.

## 0.8.9 (2026-12-01)

Changed:

- The start page, with no repository open, is one column: the name, a tile each for Clone, Open folder, Initialize and Scan with a line on what it does, the path box, and the repositories opened before as rows with the folder's name ahead of its path. It scrolls in a short window.
- The commit box is tidier. Sign-off, GPG/SSH sign, Skip hooks and the author are in one Options menu, which says how many are on and stays open while they're ticked.
- In a narrow Changes column, a section's title and "Commit to" end in an ellipsis in place of running under the buttons beside them.
- Section titles are written as words, not capitals: "Staged (2)", "API tokens (5)", and the figures at the top of Home.
- An empty view has a small picture over its words where there's room for one.
- Keyboard shortcuts are drawn as keys, in the F1 list, on Home and on the start page.
- A pull request's title is larger than what's under it, and its checks are rows in a card, each with a mark for how it went as well as the word.
- Credentials shows each kind of secret in a card of its own, and Stash Hunks gives each file a heading and each hunk an outline.
- Drop-down lists end in the same caret as menu buttons. The names in the More list line up. A tab's close button is quieter until the pointer is on it.
- The graph's minimap marks the part in view with a soft lens, and the merge view's sideways scroll bar is no brighter than the buttons.
- Toasts are rounded cards, each with a mark for whether something finished or needs a look.

Fixed:

- Paths in the start page's list and the Scan dialog no longer show Windows' `\\?\` prefix.
- Settings, Workflow: Check now sits at the right of its row, as every other control does.

## 0.8.8 (2026-11-22)

Added:

- The branch picked in Branches' Compare with box is remembered for each repository, and is picked again when the repository opens. Picking Nothing forgets it.

## 0.8.7 (2026-11-22)

Added:

- Branches has a Compare with box at its top. Pick any local or remote branch, and each local branch shows how many commits it has that the picked one hasn't, and how many it's missing, in grey beside its other marks, with the same in words in its tooltip. It starts at Nothing, and nothing is counted until a branch is picked.

## 0.8.6 (2026-11-22)

Changed:

- A new look. The window is a set of rounded cards on a darker background: the sidebar, each pane of views, and Details, with room between them. Each pane's tabs sit along the top of its card. Buttons, rows, menus and dialogs have rounder corners, menus and dialogs have soft shadows, and the status bar is quiet, on the window's background in place of the accent.
- The Dark and Light themes are cooler slate tones, with a blue accent.
- The interface is set in Inter, built in, so it looks the same on every system. Settings, Appearance, System interface font goes back to the system's own.
- The title bar's repository tabs are rounded tiles, and the command palette's field shows its keys in a badge.
- The rail's icons are quiet until a view is in front, and then take their group's colour. Toolbar icon buttons have no outline until the pointer is over them.
- On Windows, the window controls are drawn as Windows 11's are, crisp at any display scale, dimmed while the window isn't in front, and the close button follows Windows 11's round corner. The window's outline is rounded to match.
- On a Mac, the window keeps the system's own traffic lights, and macOS moves, resizes and outlines it as it does any other window. The title bar is drawn underneath, with room for the lights at its left, and the command palette's field says ⌘P.

Added:

- A right-click on the title bar's empty space opens the window menu: Restore, Minimize, Maximize and Close. Not on a Mac, where title bars don't have one.

## 0.8.5 (2026-11-21)

Fixed:

- In the merge tool, the scroll bar under the panes is always shown, so lines wider than their pane can be scrolled to their end. Shift and the mouse wheel scroll them sideways too.

## 0.8.4 (2026-11-18)

Changed:

- In the sidebar, the row you clicked last stays lit: a commit, branch, tag, stash, worktree, contributor or submodule.
- The current branch has a check mark in place of its dot, instead of a lit row, and so does the worktree that's open.

## 0.8.3 (2026-11-16)

Changed:

- On a Mac, Update and restart updates gitem.app too. It downloads the release's disk image, checks it against the release's checksums, and replaces gitem.app with the app inside only if that's the same app at the release's version, signed with a Developer ID by the same team and notarized by Apple. The old app stays if anything fails, and the new one starts once gitem has closed. A copy that's ad hoc signed, run from its disk image or straight from Downloads, or in a folder you can't write to, says why and what to do instead. Homebrew's is still updated by `brew upgrade --cask gitem`.

## 0.8.2 (2026-11-16)

Added:

- A disk image for Macs with Apple silicon, `gitem-0.8.2-macos-arm64.dmg`: gitem.app with its icon, signed with a Developer ID and notarized by Apple, so it opens without a warning. Open it and drag gitem to Applications. The universal tar.gz is still there.

Changed:

- On a Mac, gitem.app finds Git, Git LFS and other tools from Homebrew when it's started from Finder, the Dock or Spotlight, as it does from a terminal. Without Git it says how to get it (`xcode-select --install` or `brew install git`).
- On a Mac, Cmd+Enter sends forms and the commit box (Ctrl+Enter on Windows and Linux), and Ctrl+Tab and Ctrl+Shift+Tab change tabs, because Cmd+Tab switches apps.
- Update and restart leaves gitem.app alone: on a Mac it says to download the release's disk image and drag gitem to Applications again.
- About lists more of the build (build kind, platform, renderer, the settings folder, next to the commit and Git) under a larger header, says the license, and has Copy info, which puts all of it on the clipboard for a bug report. It replaces the button that copied only the commit.
- Settings, Workflow, Updates has what About has for updates: Check now, with the answer beside it, and the offer of a release that was found with Update and restart and its progress.
- The gitem mark in the title bar answers to the pointer like the buttons beside it: a fill behind it, and the mark a little larger.
- A release is published by the release workflow as soon as every build is done, instead of waiting as a draft, and the package manifests are attached right after.

Fixed:

- On a Mac, Quit and Cmd+Q ask about unsaved edits like closing the window does, instead of ending gitem at once. As Git's merge tool, ending at once also told Git the merge was done.

## 0.8.1 (2026-11-11)

A small release, and the first one gitem 0.8.0 can install by itself with Update and restart.

Changed:

- SQLite, which keeps gitem's own data, is updated (rusqlite 0.42) for a security fix in the bundled library (RUSTSEC-2026-0459).

## 0.8.0 (2026-11-11)

Added:

- Update and restart. When a newer release is out, gitem offers it in the corner of the window and in About, and one click downloads it, checks it against the release's SHA-256 checksums, replaces this copy and starts the new one. Nothing is downloaded before the click, unsaved work still gets its question, and a failed update leaves the version you have. It works for the Windows installer, the zip and tar.gz builds and the AppImage. A copy installed by Scoop, winget, Homebrew or a Linux package is left to that, with the command that updates it.

Changed:

- Check for updates is on unless you turn it off in Settings, Workflow, for everyone: it used to be off unless turned on. Once a day gitem asks GitHub for the latest release, and the request carries nothing but gitem's name and version. Setting `GITEM_NO_UPDATE_CHECK` in the environment also stops it.

## 0.7.3 (2026-11-11)

Fixed:

- A remote's branches in the sidebar are grouped into folders by the `/` in their names, as local branches are: `origin/ulas/branch-a` and `origin/ulas/branch-b` sit in a `ulas` folder under origin, not in one flat list. Each folder opens and closes on its own.

## 0.7.2 (2026-11-10)

Changed:

- Branches wear the colour of their lane in the graph: their badges there and in Details, and their names and dots in the sidebar's branch list, so you can tell at a glance which line is which branch. Tags and stashes keep their own colours, and a branch that isn't in the graph keeps the plain look.

## 0.7.1 (2026-11-10)

Changed:

- Every one-line text box has a × at its end while there's text in it, which empties it and leaves the keyboard there: find in files, filters, branch names, settings and the rest.

## 0.7.0 (2026-11-10)

Added:

- Find in files, with Ctrl+Shift+F: the text of every file, searched as you type, in the sidebar's new Search view or in a tab of its own. Results come in as they're found, grouped by file with the matches marked and git's mark beside each file, and a click opens the file at the match, selected. Match case, whole words and regular expressions are switches beside the box (Alt+C, Alt+W, Alt+R); files to include and exclude take globs such as `*.rs` or `src/**`; what `.gitignore` leaves out is skipped unless you ask. Look in the whole working tree, only the changed files, only the files open in editors (unsaved edits included), or the files at any commit, branch or tag. F4 and Shift+F4 go through the results, Up and Down in the box bring back earlier searches, and Find in folder… in the Files tree looks in one folder. The results keep up as files change. The search runs inside gitem on every core and finds the first result in a few milliseconds even in a large tree. At a revision, git hands over the files and the same search reads them, so regular expressions, searches across lines, the globs and the size limit work there as they do on disk. Settings, Editing has its own group: search as you type or on Enter, globs always left out, the largest file searched, and how many files are read at once. It replaces Search contents.

Changed:

- Fetch's key is now Ctrl+Shift+J: Ctrl+Shift+F is Find in files, as in most editors. Keys you've set yourself in Settings stay as they are.

- Home is laid out again as cards: the repository's name and host at the top, four tiles for the branch, changes, stashes and worktrees, quick-start tiles, recent commits with their authors, recent branches and workspaces. It stays readable on a wide window and stacks into one column on a narrow one.
- Home has Git on this computer, for the global config every repository starts with: your name and email (with a warning when they aren't set), the default branch name, how pull joins branches (merge, rebase or fast-forward only), line endings, publishing new branches on first push, pruning on fetch, remembering conflict resolutions and signing commits. Where this repository sets its own value, it says so.

## 0.6.1 (2026-11-08)

Changed:

- Check for updates (off unless you turn it on in Settings) asks GitHub for the latest release, the first one with downloads.
- The rail's Editor icon turns IDE mode on and off, and is lit while it's on, rather than opening an empty editor tab.
- The file view has Edit, opening the file in the editor at the line you were reading, and the editor has Blame, leading back to it.
- Fetch, Pull and Push in the toolbar show their action under way, with git's percentage and a bar along the button, and can't be pressed again until it's done, nor can their keys. Waiting behind something else, they say queued. The same goes for the buttons in Tools, Repository Health, Clean up branches and a pull request's Update, and the commit button says Committing… while it does.
- A file opens in the editor from history as well: the file view at an older revision has Edit current, a blame line's menu has Edit at this line, a diff's toolbar has Edit, at the first change, and every file menu on a revision has Edit the current version. Each opens the file as it is now.
- A double click on a preview's tab, a diff or a file opened from the Files tree, keeps it open, as Keep open in its menu does.
- A changed file in Changes shows small buttons under the pointer: open it in the editor, discard its changes or delete it if it's new (asking first), and stage or unstage it. A folder in the tree has the same for everything in it, discarding only its tracked files. The right-click menu is unchanged.

Fixed:

- Reveal in file manager opens the folder in the file manager Windows has registered for folders, such as Directory Opus, Files or XYplorer, rather than always in Explorer. With Explorer it still selects the file.
- On Windows, switching keyboard layout while gitem ran (Win+Space, Alt+Shift) froze it, and no key worked after. The renderer's OpenGL backend, which gitem doesn't draw with, kept a hidden window that never answered the switch; it's no longer started. `WGPU_BACKEND` can still choose it.

## 0.6.0 (2026-11-08)

Added:

- IDE mode (`Ctrl+Shift+E`): a click in the Files tree opens the file for editing, as a preview the next click replaces, and a double click keeps it. Edit is in every working-tree file's menu either way. The editor has syntax colours, several carets, find and replace, bracket pairs, auto-indent, comment toggling, moving and copying lines and go to line, and keeps line endings, a byte order mark and UTF-16 as they were. It marks what changed against the index and HEAD beside each line, stages or reverts one change at a time, shows the line's blame through unsaved edits, reloads a file changed on disk or asks first if it's been edited, and asks before a checkout, pull or the like rewrites a file with unsaved edits. Word wrap (`Alt+Z`), folding by indent, a minimap, Windows-1252 files saved in their own encoding, palette commands for the editor, and search hits opening in it. Turning IDE mode on offers the IDE layout. An outline of the file's definitions (`Ctrl+Shift+O`), read from the syntax with the optional `tree-sitter` build, which folds by syntax too. Saving when the window loses focus, as a setting. A place for a language server to plug in, with its problems underlined.
- Docking: a tab's menu splits it right or down, keeps a preview, closes the others or those to its right, and has its pane fill the window (`Ctrl+Shift+M`). Tab icons and an unsaved dot, a themed drop overlay, two built-in layouts and saved ones that keep every open tab, and `F6` / `Ctrl+K` then an arrow between panes.
- Any view in the More list can be pinned to the rail, and any rail icon but Settings taken off it.
- A Pull Request tab with files, diffs, checks, conversation, a verdict, comments on a line, and a choice of merge method. Everything you're involved in across a host, in Launchpad. A commit's pull request, in Details.
- Undo in the toolbar for merge, rebase, pull, reset, cherry-pick, revert, branch delete, stash drop, discard and deleting untracked files, with Redo after one that moved HEAD.
- Clean up branches, and fast-forwarding a branch you aren't on.
- Find in a diff, search of file contents, a conflict check in the rebase editor, and a push of a whole stack.
- The commit template and recent messages in the commit box, resetting author or date on amend.
- Choices of remote, replacing and all-at-once for tags. Merge favouring a side, with your own message. Cherry-pick of a merge commit or a range. Revert of a graph selection. Partial clones, and unshallow.
- Replies within a review thread on GitHub, GitLab, Bitbucket, Bitbucket Server and Azure DevOps, with the conversation shown in threads. Gitea says it can't.
- A line in the status bar across open repositories, with a row for each that goes to it.
- With no repository open: the palette, Pull requests I'm in, Credentials.
- Stash Hunks, whose stash pops back with the rest of the file still changed.
- An opt-in branch model: start and finish feature, release and hotfix branches.
- SVG drawn in the file view and diffs, in a process of its own, with hostile files refused or kept to size, and the process killed after 10 seconds or when the view moves on.
- Several branches picked in the sidebar with `Ctrl+click`, deleted together.
- Keys for lists and views can be changed, as well as the main commands.
- Optional: a system notification on Windows, Linux (`notify-send`) and macOS (`osascript`), the last two never yet run; names on the rail, staging and committing in Details.
- An AppImage script and a release job for it, neither of them run yet.
- Your own diff and merge tools and terminal. Pull all and open all in a workspace. Changeable keys. One window. Open in gitem in Explorer. Settings export and import. An installer script and an opt-in update check.

Changed:

- Buttons, small buttons, menus, text boxes and icon buttons in a row all stand 24 px tall.
- The Git page's editor setting is now called Editor program, beside gitem's own editor.
- Launchpad doesn't offer Approve on your own pull request, or Merge on a draft or one with conflicts.
- A force push of the default branch asks first, even with a lease.
- Everything I'm in asks every host your recent repositories use that has a saved token, not just this repository's, and only when you click. Each host's failure shows beside what the others found.
- A restored Search or Compare tab keeps its query, and waits for you to run it.
- Undoing a rebase puts back the other branches it moved with `--update-refs`, unless they've moved since.
- Check for conflicts says plainly that it needs git 2.40, on an older one.
- The graph holds much less memory on a history with many lanes, and draws only the lanes its column has room for.

Fixed:

- A remote branch whose name is taken goes to the local branch rather than failing.
- A pull request with no date from its host no longer says `56 years ago`.
- Rebase stack goes onto what the bottom of the stack sits on. It used to go onto the branch just below, which moved nothing else.
- Replies on Bitbucket Server, which the conversation left out, are shown.
- Tag, stash, worktree and submodule rows in the sidebar have names for a screen reader.

Earlier work isn't listed here. `git log` has it.
