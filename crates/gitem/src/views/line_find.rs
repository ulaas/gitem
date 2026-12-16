//! Find in a file or in either diff layout. A scan owns a shared snapshot.
//! While one is running, keep only the newest request and discard stale hits.
use egui::{Key, RichText, Ui};
use regex::{Regex, RegexBuilder};

use crate::action::Cx;
use crate::chrome::icon;
use crate::task::Task;
use crate::widgets::{input, small_button, small_icon_button, spinner, toggle};

#[derive(Default)]
pub(super) struct LineFind {
    pub open: bool,
    query: String,
    case: bool,
    regex: bool,
    focus: bool,
    dirty: bool,
    worker: Task<Vec<usize>>,
    hits: Vec<usize>,
    pos: usize,
    /// The row of the current match across a [`LineFind::refresh`], to stay on it.
    keep: Option<usize>,
}

fn pattern(query: &str, case: bool, regex: bool) -> Result<Regex, String> {
    let source = if regex { query.to_owned() } else { regex::escape(query) };
    RegexBuilder::new(&source).case_insensitive(!case).build().map_err(|e| e.to_string())
}

impl LineFind {
    /// Starts over from the first match: for another query, file or layout.
    pub fn invalidate(&mut self) {
        self.dirty = true;
        self.hits.clear();
        self.pos = 0;
        self.keep = None;
        self.worker.error = None;
    }

    /// The same text read again, as after a refresh of the repository's status: searches it
    /// again but stays on the match it was at, and leaves the view where it is. Starting over
    /// would throw someone stepping through matches back to the first every time a file
    /// watcher fires.
    pub fn refresh(&mut self) {
        let keep = self.hits.get(self.pos).copied().or(self.keep);
        self.invalidate();
        self.keep = keep;
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.focus = self.open;
        self.invalidate();
    }

    pub fn hit(&self, row: usize) -> Option<bool> {
        self.hits.binary_search(&row).ok().map(|i| i == self.pos)
    }

    /// Returns the row to reveal. The caller invalidates when its snapshot changes.
    pub fn bar(&mut self, ui: &mut Ui, cx: &Cx, hint: &str, scan: Option<impl FnOnce(&Regex) -> Vec<usize> + Send + 'static>) -> Option<usize> {
        let active = cx.in_front && !cx.dialog_open;
        let keys = &cx.settings.key_bindings;
        let pressed = |name| active && ui.input(|i| crate::keys::context_pressed(i, keys, name));
        if pressed("find") {
            self.toggle();
        }
        if !self.open {
            return None;
        }
        let mut next = pressed("find_next");
        let mut prev = pressed("find_prev");
        let mut close = active && ui.input(|i| i.key_pressed(Key::Escape));
        let mut reveal = false;
        if self.worker.poll() {
            if self.dirty {
                self.worker.value = None;
                self.worker.error = None;
            } else if let Some(rows) = self.worker.value.take() {
                let kept = self.keep.take();
                self.pos = kept.map_or(0, |row| rows.partition_point(|&r| r < row).min(rows.len().saturating_sub(1)));
                // Still on the match it was at: the view is already there.
                reveal = kept.is_none_or(|row| rows.get(self.pos) != Some(&row));
                self.hits = rows;
            }
        }
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() - 240.0).clamp(120.0, 290.0);
            let r = ui.add(input(&mut self.query).hint_text(hint).desired_width(width));
            if std::mem::take(&mut self.focus) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if ui.input(|i| i.modifiers.shift) {
                    prev = true
                } else {
                    next = true
                }
                r.request_focus();
            }
            if r.changed() | toggle(ui, &mut self.case, "Aa", "Match case") | toggle(ui, &mut self.regex, ".*", "Regular expression") {
                self.invalidate();
            }
            prev |= small_icon_button(ui, icon::CARET_UP, "Previous match", &crate::keys::context_label(keys, "find_prev")).clicked();
            next |= small_icon_button(ui, icon::CARET_DOWN, "Next match", &crate::keys::context_label(keys, "find_next")).clicked();
            if let Some(error) = &self.worker.error {
                ui.label(RichText::new("Search failed").small().color(cx.pal.danger)).on_hover_text(error);
            } else if !self.query.is_empty() {
                if self.worker.busy() {
                    ui.add(spinner(13.0));
                } else if !self.dirty {
                    let count = if self.hits.is_empty() { "No matches".into() } else { format!("{} of {}", self.pos + 1, self.hits.len()) };
                    ui.label(RichText::new(count).small().color(cx.pal.dim));
                }
            }
            close |= small_button(ui, "Close").clicked();
        });
        if close {
            self.toggle();
            return None;
        }
        if self.dirty
            && !self.worker.busy()
            && let Some(scan) = scan
        {
            self.dirty = false;
            if !self.query.is_empty() {
                let (q, case, regex) = (self.query.clone(), self.case, self.regex);
                self.worker.spawn(ui.ctx(), move || pattern(&q, case, regex).map(|p| scan(&p)));
            }
        }
        let n = self.hits.len();
        if n > 0 && (next || prev) {
            self.pos = if prev { (self.pos + n - 1) % n } else { (self.pos + 1) % n };
            reveal = true;
            ui.ctx().request_repaint();
        }
        reveal.then(|| self.hits.get(self.pos).copied()).flatten()
    }
}

#[test]
fn literal_regex_and_case_are_independent() {
    assert!(pattern("a.b", false, false).unwrap().is_match("A.B"));
    assert!(!pattern("a.b", false, false).unwrap().is_match("axb"));
    assert!(pattern("a.b", true, true).unwrap().is_match("axb"));
    assert!(!pattern("a.b", true, true).unwrap().is_match("Axb"));
    assert!(pattern("[", false, true).is_err());
    assert!(pattern("[", false, false).unwrap().is_match("["));
}
