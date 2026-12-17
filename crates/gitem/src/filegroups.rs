//! Changed files grouped by the kind of work they belong to: Rust, C and C++, Web and so on.
//! Shared by every list of changed files, so they group, order and look the same.
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Align2, Color32, Rect, Response, Ui, pos2};
use gitem_core::settings::{GroupSort, Settings};

use crate::action::Action;
use crate::chrome::{self, icon};
use crate::theme::Palette;
use crate::widgets::{keyed_row, mono, prop};

/// What kind of work a file is part of. A file is in exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Rust,
    C,
    Web,
    Python,
    Go,
    Jvm,
    DotNet,
    Apple,
    Ruby,
    Php,
    Shell,
    Database,
    Build,
    Docs,
    Config,
    Media,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Rust => "Rust",
            Kind::C => "C and C++",
            Kind::Web => "Web",
            Kind::Python => "Python",
            Kind::Go => "Go",
            Kind::Jvm => "Java and Kotlin",
            Kind::DotNet => ".NET",
            Kind::Apple => "Swift and Apple",
            Kind::Ruby => "Ruby",
            Kind::Php => "PHP",
            Kind::Shell => "Shell scripts",
            Kind::Database => "Database",
            Kind::Build => "Build and CI",
            Kind::Docs => "Docs",
            Kind::Config => "Config and data",
            Kind::Media => "Images and media",
            Kind::Other => "Other",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Kind::Rust => icon::FILE_RS,
            Kind::C => icon::FILE_CPP,
            Kind::Web => icon::GLOBE,
            Kind::Python => icon::FILE_PY,
            Kind::Go => icon::BRACKETS_CURLY,
            Kind::Jvm => icon::COFFEE,
            Kind::DotNet => icon::FILE_C_SHARP,
            Kind::Apple => icon::APPLE_LOGO,
            Kind::Ruby => icon::DIAMOND,
            Kind::Php => icon::BRACKETS_ANGLE,
            Kind::Shell => icon::TERMINAL_WINDOW,
            Kind::Database => icon::DATABASE,
            Kind::Build => icon::HAMMER,
            Kind::Docs => icon::BOOK_OPEN_TEXT,
            Kind::Config => icon::SLIDERS_HORIZONTAL,
            Kind::Media => icon::IMAGE,
            Kind::Other => icon::FILE,
        }
    }

    /// The colour of its icon. The plainest kinds have none of their own.
    pub fn tint(self, p: &Palette) -> Color32 {
        let series = match self {
            Kind::Rust => 1,
            Kind::Web | Kind::Go => 0,
            Kind::Build => 3,
            Kind::Python | Kind::Shell => 2,
            Kind::Jvm | Kind::Ruby => 7,
            Kind::C | Kind::DotNet | Kind::Php => 6,
            Kind::Apple | Kind::Media | Kind::Database => 4,
            Kind::Docs => 5,
            Kind::Config | Kind::Other => return p.dim,
        };
        p.series_text(series)
    }
}

/// Which kind a path is. A file's whole name says more than its extension (`Cargo.toml` is
/// Rust, not config), and so does a folder such as `.github`, so those are asked first.
pub fn kind_of(path: &str) -> Kind {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let inside = |folder: &str| lower.starts_with(folder) || lower.contains(&format!("/{folder}"));
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
    match name {
        "cargo.toml" | "cargo.lock" | "rust-toolchain" | "rust-toolchain.toml" | "rustfmt.toml" | ".rustfmt.toml" | "clippy.toml" | ".clippy.toml" => return Kind::Rust,
        "cmakelists.txt" | "cmakepresets.json" | "meson.build" | "conanfile.txt" | "vcpkg.json" | ".clang-format" | ".clang-tidy" | "compile_commands.json" => return Kind::C,
        "package.json" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "pnpm-workspace.yaml" | "bun.lockb" | "bun.lock" | ".npmrc" | ".nvmrc" | ".babelrc" | ".browserslistrc" | "deno.json" => return Kind::Web,
        "pyproject.toml" | "setup.py" | "setup.cfg" | "pipfile" | "pipfile.lock" | "poetry.lock" | "uv.lock" | "tox.ini" | "pytest.ini" | "manifest.in" | ".python-version" | "conftest.py" => return Kind::Python,
        "go.mod" | "go.sum" | "go.work" | "go.work.sum" => return Kind::Go,
        "pom.xml" | "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts" | "gradlew" | "gradlew.bat" | "gradle.properties" | "build.sbt" => return Kind::Jvm,
        "nuget.config" | "global.json" | "directory.build.props" | "directory.build.targets" | "directory.packages.props" | "packages.config" => return Kind::DotNet,
        "podfile" | "podfile.lock" | "cartfile" | "cartfile.resolved" | "info.plist" | "package.resolved" => return Kind::Apple,
        "gemfile" | "gemfile.lock" | "rakefile" | ".ruby-version" | ".rubocop.yml" => return Kind::Ruby,
        "composer.json" | "composer.lock" | "artisan" | "phpunit.xml" => return Kind::Php,
        "makefile" | "gnumakefile" | "justfile" | "jenkinsfile" | "procfile" | "vagrantfile" | "taskfile.yml" | "taskfile.yaml" | ".gitlab-ci.yml" | ".travis.yml" | "azure-pipelines.yml" | "compose.yml" | "compose.yaml" | ".dockerignore" | "build.ninja" => return Kind::Build,
        "authors" | "notice" | "copying" | "codeowners" | "maintainers" => return Kind::Docs,
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".editorconfig" | ".mailmap" => return Kind::Config,
        _ => {}
    }
    if inside(".cargo/") {
        return Kind::Rust;
    }
    if inside(".github/") || inside(".circleci/") || inside(".gitlab/") || starts(&["dockerfile", "docker-compose", "containerfile"]) {
        return Kind::Build;
    }
    if inside("gradle/wrapper/") {
        return Kind::Jvm;
    }
    if starts(&["tsconfig.", "jsconfig.", ".eslintrc", ".prettierrc", ".stylelintrc", "eslint.config.", "prettier.config.", "vite.config.", "vitest.config.", "webpack.config.", "rollup.config.", "next.config.", "nuxt.config.", "tailwind.config.", "postcss.config.", "svelte.config.", "astro.config.", "babel.config.", "jest.config.", "playwright.config."]) {
        return Kind::Web;
    }
    if starts(&["requirements"]) && name.ends_with(".txt") {
        return Kind::Python;
    }
    if starts(&[".env"]) {
        return Kind::Config;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let by_extension = match ext {
        "rs" => Kind::Rust,
        "c" | "h" | "cc" | "cpp" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "h++" | "inl" | "ipp" | "tcc" | "cmake" | "vcxproj" | "filters" => Kind::C,
        "html" | "htm" | "xhtml" | "css" | "scss" | "sass" | "less" | "styl" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" | "vue" | "svelte" | "astro" | "ejs" | "hbs" | "pug" | "webmanifest" => Kind::Web,
        "py" | "pyi" | "pyx" | "pxd" | "pyw" | "ipynb" => Kind::Python,
        "go" => Kind::Go,
        "java" | "kt" | "kts" | "scala" | "sc" | "groovy" | "gradle" | "clj" | "cljs" | "jar" => Kind::Jvm,
        "cs" | "fs" | "fsx" | "vb" | "csproj" | "fsproj" | "vbproj" | "sln" | "slnx" | "xaml" | "razor" | "cshtml" | "resx" | "props" | "targets" => Kind::DotNet,
        "swift" | "m" | "mm" | "xib" | "storyboard" | "pbxproj" | "xcconfig" | "entitlements" | "plist" | "xcscheme" | "xcworkspacedata" => Kind::Apple,
        "rb" | "erb" | "gemspec" | "rake" => Kind::Ruby,
        "php" | "phtml" => Kind::Php,
        "sh" | "bash" | "zsh" | "fish" | "ksh" | "ps1" | "psm1" | "psd1" | "bat" | "cmd" | "awk" => Kind::Shell,
        "sql" | "psql" | "ddl" | "prisma" | "sqlite" | "db" => Kind::Database,
        "mk" | "tf" | "tfvars" | "nix" | "dockerfile" | "bazel" | "bzl" | "ninja" => Kind::Build,
        "md" | "markdown" | "mdx" | "rst" | "txt" | "adoc" | "asciidoc" | "org" | "tex" | "rtf" | "pdf" | "docx" | "odt" => Kind::Docs,
        "json" | "jsonc" | "json5" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "config" | "xml" | "properties" | "csv" | "tsv" | "lock" => Kind::Config,
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "bmp" | "icns" | "tif" | "tiff" | "avif" | "psd" | "xcf" | "mp3" | "wav" | "ogg" | "flac" | "mp4" | "webm" | "mov" | "avi" | "ttf" | "otf" | "woff" | "woff2" | "eot" => Kind::Media,
        _ => Kind::Other,
    };
    // `README`, `LICENSE.txt`, `CHANGELOG.md`; but `changelog.rs` is code.
    if matches!(by_extension, Kind::Other | Kind::Config) && starts(&["readme", "license", "licence", "changelog", "contributing", "code_of_conduct"]) {
        return Kind::Docs;
    }
    by_extension
}

/// One kind's files, as positions in the list they came from, in the order they came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: Kind,
    pub items: Vec<usize>,
}

/// Sorts `(position, path)` pairs into groups. Kinds with no files have no group. By name,
/// Other comes last, as the group for what has no name.
pub fn group<'a>(files: impl IntoIterator<Item = (usize, &'a str)>, sort: GroupSort) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (at, path) in files {
        let kind = kind_of(path);
        match groups.iter_mut().find(|g| g.kind == kind) {
            Some(g) => g.items.push(at),
            None => groups.push(Group { kind, items: vec![at] }),
        }
    }
    let by_name = |g: &Group| (g.kind == Kind::Other, g.kind.label().to_lowercase());
    match sort {
        GroupSort::Name => groups.sort_by_cached_key(by_name),
        GroupSort::MostFiles => groups.sort_by_cached_key(|g| (std::cmp::Reverse(g.items.len()), by_name(g))),
        GroupSort::FewestFiles => groups.sort_by_cached_key(|g| (g.items.len(), by_name(g))),
    }
    groups
}

/// A line of a grouped list that isn't a tree: a group's heading, or a file by its position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Group { kind: Kind, count: usize, open: bool },
    File(usize),
}

/// A flat list's lines when grouped, kept until what they were made from changes: sorting
/// thousands of paths is not for every frame. Also which groups are closed.
#[derive(Default)]
pub struct Grouped {
    made_for: Option<u64>,
    lines: Arc<Vec<Line>>,
    closed: HashSet<Kind>,
    closed_gen: u64,
}

impl Grouped {
    /// `stamp` is anything that changes when the files do. `files` is only asked for then.
    pub fn lines<'a, I: IntoIterator<Item = (usize, &'a str)>>(&mut self, stamp: impl Hash, sort: GroupSort, files: impl FnOnce() -> I) -> Arc<Vec<Line>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (stamp, sort, self.closed_gen).hash(&mut h);
        let key = h.finish();
        if self.made_for != Some(key) {
            let mut lines = Vec::new();
            for g in group(files(), sort) {
                let open = !self.closed.contains(&g.kind);
                lines.push(Line::Group { kind: g.kind, count: g.items.len(), open });
                if open {
                    lines.extend(g.items.into_iter().map(Line::File));
                }
            }
            self.lines = Arc::new(lines);
            self.made_for = Some(key);
        }
        self.lines.clone()
    }

    /// Closes a group, or opens it again.
    pub fn toggle(&mut self, kind: Kind) {
        if !self.closed.remove(&kind) {
            self.closed.insert(kind);
        }
        self.closed_gen += 1;
    }
}

/// The accessible name of the button that [`button`] draws.
pub const BUTTON: &str = "Group files";

/// The button beside a list of changed files: its menu turns grouping on and picks the order
/// of the groups. One choice for every list, kept in settings. Lit while grouping is on.
pub fn button(ui: &mut Ui, settings: &Settings, out: &mut Vec<Action>, p: &Palette) {
    let (on, sort) = (settings.files_grouped, settings.files_group_sort);
    let resp = chrome::icon_button(ui, icon::STACK, BUTTON, "By kind of work: Rust, Web, Docs and so on", on, p);
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(190.0);
        let mut grouped = on;
        if ui.checkbox(&mut grouped, "Group by kind").changed() {
            out.push(Action::Settings(Box::new(move |s| s.files_grouped = grouped)));
        }
        ui.separator();
        ui.label(egui::RichText::new("Order groups by").small().color(p.dim));
        for (choice, name) in [(GroupSort::Name, "Name"), (GroupSort::MostFiles, "Most files first"), (GroupSort::FewestFiles, "Fewest files first")] {
            // Picking an order is asking for groups.
            if ui.radio(on && sort == choice, name).clicked() {
                out.push(Action::Settings(Box::new(move |s| {
                    s.files_grouped = true;
                    s.files_group_sort = choice;
                })));
            }
        }
    });
}

/// A group's heading in a list: caret, the kind's icon and name, and how many files. As tall
/// as a file's row. `key` tells it from the same kind's heading in another list on screen.
pub fn heading(ui: &mut Ui, key: impl Hash + std::fmt::Debug, kind: Kind, count: usize, open: bool, p: &Palette) -> (Rect, Response) {
    let (rect, resp) = keyed_row(ui, 22.0, false, p, (key, kind));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, kind.label()));
    if !ui.is_rect_visible(rect) {
        return (rect, resp);
    }
    let y = rect.center().y;
    let painter = ui.painter();
    painter.text(pos2(rect.left() + 10.0, y), Align2::CENTER_CENTER, if open { icon::CARET_DOWN } else { icon::CARET_RIGHT }, prop(10.5), p.faint);
    // The icon on a chip of its own colour, which tells a heading from a folder at a glance.
    let tint = kind.tint(p);
    let chip = Rect::from_center_size(pos2(rect.left() + 28.0, y), egui::vec2(18.0, 18.0));
    painter.rect_filled(chip, 5.0, tint.gamma_multiply(0.16));
    painter.text(chip.center(), Align2::CENTER_CENTER, kind.glyph(), prop(13.0), tint);
    // The count in a pill, as a tally of what's under the heading rather than part of a name.
    let n = painter.layout_no_wrap(crate::widgets::grouped(count), mono(10.5), p.dim);
    let pill = Rect::from_center_size(pos2(rect.right() - 8.0 - n.size().x / 2.0 - 5.0, y), egui::vec2(n.size().x + 10.0, 15.0));
    painter.rect_filled(pill, 7.5, p.panel2);
    painter.galley(pill.center() - n.size() / 2.0, n, p.dim);
    let text = Rect::from_min_max(pos2(rect.left() + 43.0, rect.top()), pos2(pill.left() - 6.0, rect.bottom()));
    painter.with_clip_rect(text.intersect(ui.clip_rect())).text(pos2(text.left(), y), Align2::LEFT_CENTER, kind.label(), crate::theme::semibold(ui.ctx(), 12.5), p.text);
    (rect, resp)
}

/// How far a file under a group's heading is set in: one level of a tree.
pub const DEPTH: usize = 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_name_says_more_than_its_extension() {
        assert_eq!(kind_of("Cargo.toml"), Kind::Rust);
        assert_eq!(kind_of("crates/gitem/Cargo.toml"), Kind::Rust);
        assert_eq!(kind_of("web/package.json"), Kind::Web);
        assert_eq!(kind_of("tsconfig.build.json"), Kind::Web);
        assert_eq!(kind_of("CMakeLists.txt"), Kind::C);
        assert_eq!(kind_of("requirements-dev.txt"), Kind::Python);
        assert_eq!(kind_of("README.md"), Kind::Docs);
        assert_eq!(kind_of("LICENSE"), Kind::Docs);
        assert_eq!(kind_of("src/changelog.rs"), Kind::Rust, "code that happens to be named like a document");
        assert_eq!(kind_of("Dockerfile.release"), Kind::Build);
        assert_eq!(kind_of("settings.json"), Kind::Config);
    }

    #[test]
    fn a_folder_can_say_what_its_files_are_for() {
        assert_eq!(kind_of(".github/workflows/ci.yml"), Kind::Build);
        assert_eq!(kind_of("sub/.github/dependabot.yml"), Kind::Build);
        assert_eq!(kind_of(".cargo/config.toml"), Kind::Rust);
        assert_eq!(kind_of("notgithub/ci.yml"), Kind::Config, "only a folder of exactly that name");
    }

    #[test]
    fn extensions_decide_the_rest_whatever_their_case() {
        assert_eq!(kind_of("src/main.rs"), Kind::Rust);
        assert_eq!(kind_of("src/MAIN.RS"), Kind::Rust);
        assert_eq!(kind_of("lib/a.hpp"), Kind::C);
        assert_eq!(kind_of("site/index.html"), Kind::Web);
        assert_eq!(kind_of("tools/run.ps1"), Kind::Shell);
        assert_eq!(kind_of("db/001_init.sql"), Kind::Database);
        assert_eq!(kind_of("assets/logo.svg"), Kind::Media);
        assert_eq!(kind_of("docs/guide.md"), Kind::Docs);
        assert_eq!(kind_of("mystery"), Kind::Other);
        assert_eq!(kind_of("a.b/noext"), Kind::Other, "a dot in a folder's name is no extension");
    }

    fn kinds(paths: &[&str], sort: GroupSort) -> Vec<(Kind, Vec<usize>)> {
        group(paths.iter().enumerate().map(|(i, p)| (i, *p)), sort).into_iter().map(|g| (g.kind, g.items)).collect()
    }

    #[test]
    fn groups_keep_their_files_in_the_order_given() {
        let got = kinds(&["b.rs", "x.md", "a.rs"], GroupSort::Name);
        assert_eq!(got, [(Kind::Docs, vec![1]), (Kind::Rust, vec![0, 2])]);
    }

    #[test]
    fn by_name_other_comes_last() {
        let got = kinds(&["zzz", "a.rs", "b.py"], GroupSort::Name);
        assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [Kind::Python, Kind::Rust, Kind::Other]);
    }

    #[test]
    fn by_count_ties_fall_back_to_name() {
        let paths = ["a.rs", "b.rs", "c.py", "d.md", "e.md", "f.md"];
        let most: Vec<Kind> = kinds(&paths, GroupSort::MostFiles).into_iter().map(|g| g.0).collect();
        assert_eq!(most, [Kind::Docs, Kind::Rust, Kind::Python]);
        let fewest: Vec<Kind> = kinds(&paths, GroupSort::FewestFiles).into_iter().map(|g| g.0).collect();
        assert_eq!(fewest, [Kind::Python, Kind::Rust, Kind::Docs]);
        let tied: Vec<Kind> = kinds(&["a.rs", "b.py"], GroupSort::MostFiles).into_iter().map(|g| g.0).collect();
        assert_eq!(tied, [Kind::Python, Kind::Rust]);
    }

    #[test]
    fn a_closed_group_keeps_its_heading_and_count() {
        let files = ["a.rs", "b.rs", "c.md"];
        let list = || files.iter().enumerate().map(|(i, p)| (i, *p));
        let mut g = Grouped::default();
        assert_eq!(g.lines(1, GroupSort::Name, list).len(), 5);
        g.toggle(Kind::Rust);
        let lines = g.lines(1, GroupSort::Name, list);
        assert_eq!(*lines, [Line::Group { kind: Kind::Docs, count: 1, open: true }, Line::File(2), Line::Group { kind: Kind::Rust, count: 2, open: false }]);
        g.toggle(Kind::Rust);
        assert_eq!(g.lines(1, GroupSort::Name, list).len(), 5);
    }

    #[test]
    fn every_kind_has_a_name_of_its_own() {
        let all = [Kind::Rust, Kind::C, Kind::Web, Kind::Python, Kind::Go, Kind::Jvm, Kind::DotNet, Kind::Apple, Kind::Ruby, Kind::Php, Kind::Shell, Kind::Database, Kind::Build, Kind::Docs, Kind::Config, Kind::Media, Kind::Other];
        let names: HashSet<&str> = all.iter().map(|k| k.label()).collect();
        assert_eq!(names.len(), all.len());
    }
}
