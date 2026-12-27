//! The window's frame: logo, titlebar, window controls, resize edges, and the icon rail of
//! views. On Windows and Linux the app draws all of it in an undecorated window. On macOS the
//! window keeps the system's own traffic lights, over a transparent title bar with the app's
//! drawn underneath, and the system moves, resizes and outlines it as it does any window.
use egui::viewport::ResizeDirection;
use egui::{Align2, Color32, CornerRadius, CursorIcon, IconData, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, ViewportCommand, WidgetInfo, Role, pos2, vec2};
pub use egui_phosphor::regular as icon;

use crate::logo;
use crate::theme::Palette;
use crate::views::Tab;
use crate::widgets::prop;

/// On macOS, near the height of the system's own title bar, so its traffic lights, centred in
/// that, line up with what the bar holds.
pub const TITLE_BAR_HEIGHT: f32 = if cfg!(target_os = "macos") { 32.0 } else { 38.0 };
pub const RAIL_WIDTH: f32 = 48.0;
/// With each view's name beside its icon, for those who turn that on.
pub const RAIL_LABELLED_WIDTH: f32 = 136.0;
const RAIL_ITEM: f32 = 36.0;
const CONTROL_WIDTH: f32 = 46.0;
/// Clear title bar kept for moving the window, however many repositories are open.
pub const TITLE_DRAG_ROOM: f32 = 28.0;
pub const COMMAND_FIELD_WIDTH: f32 = 260.0;
/// A repository's tab doesn't get narrower than this. Past that they go in a list.
const MIN_REPO_TAB: f32 = 96.0;
const RESIZE_EDGE: f32 = 6.0;
const RESIZE_CORNER: f32 = 10.0;
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);
/// What the system's traffic lights take at the left of a macOS title bar.
pub const MAC_TRAFFIC_LIGHTS: f32 = 78.0;
/// The radius Windows 11 rounds a window's corners to.
const WIN11_CORNER: u8 = 8;

/// The system draws the window buttons, and moves, resizes and outlines the window: macOS.
pub const NATIVE_CONTROLS: bool = cfg!(target_os = "macos");

/// Room kept at the title bar's left for the system's window buttons. They go in full screen.
pub fn leading_inset(ctx: &egui::Context) -> f32 {
    if NATIVE_CONTROLS && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) { MAC_TRAFFIC_LIGHTS } else { 0.0 }
}

/// Windows 11 or later, whose windows have round corners.
pub fn is_windows_11() -> bool {
    #[cfg(windows)]
    {
        static ELEVEN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ELEVEN.get_or_init(|| windows_build() >= 22000)
    }
    #[cfg(not(windows))]
    false
}

/// The build number of Windows, from ntdll, which tells it as it is: the usual call reports
/// whatever an app's manifest claims to know about.
#[cfg(windows)]
fn windows_build() -> u32 {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    #[repr(C)]
    struct Version {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    let name: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
    // SAFETY: ntdll is in every process; RtlGetVersion has this signature and only fills the
    // struct, whose size field it reads first.
    unsafe {
        let module = GetModuleHandleW(name.as_ptr());
        if module.is_null() {
            return 0;
        }
        let Some(f) = GetProcAddress(module, c"RtlGetVersion".as_ptr().cast()) else { return 0 };
        let get: unsafe extern "system" fn(*mut Version) -> i32 = std::mem::transmute(f);
        let mut v = Version { size: size_of::<Version>() as u32, major: 0, minor: 0, build: 0, platform: 0, service_pack: [0; 128] };
        if get(&mut v) == 0 { v.build } else { 0 }
    }
}

// ---- logo --------------------------------------------------------------------

pub fn paint_logo(painter: &egui::Painter, rect: Rect) {
    let at = |(x, y): logo::Point| rect.min + vec2(x * rect.width(), y * rect.height());
    for (points, (r, g, b)) in logo::FACETS {
        let color = Color32::from_rgb(r, g, b);
        let pts: Vec<Pos2> = points.iter().map(|p| at(*p)).collect();
        // The hairline stroke closes the seams between facets.
        painter.add(Shape::convex_polygon(pts, color, Stroke::new(0.4, color)));
    }
    let scale = rect.width();
    for (a, b) in logo::EDGES {
        painter.line_segment([at(a), at(b)], Stroke::new(logo::EDGE_WIDTH * scale, Color32::WHITE));
    }
    for n in logo::NODES {
        painter.circle_filled(at(n), logo::NODE_RADIUS * scale, Color32::WHITE);
    }
}

pub fn logo_icon(size: u32) -> IconData {
    IconData { rgba: logo::rgba(size), width: size, height: size }
}

/// A gitem window with the logo. Undecorated, with the app's own frame; on macOS, the
/// system's frame and traffic lights over a title bar the app draws.
pub fn viewport(title: &str, size: [f32; 2]) -> egui::ViewportBuilder {
    let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_icon(std::sync::Arc::new(logo_icon(64)));
    if NATIVE_CONTROLS { builder.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false) } else { builder.with_decorations(false) }
}

// ---- buttons -----------------------------------------------------------------

fn tooltip(resp: Response, name: &str, tip: &str, p: &Palette) -> Response {
    let (dim, has_tip) = (p.dim, !tip.is_empty());
    resp.on_hover_ui(|ui| {
        ui.set_max_width(260.0);
        ui.label(RichText::new(name).strong());
        if has_tip {
            ui.label(RichText::new(tip).color(dim));
        }
    })
}

/// A square button showing only an icon. `name` is its tooltip and accessible name.
pub fn icon_button(ui: &mut Ui, glyph: &str, name: &str, tip: &str, on: bool, p: &Palette) -> Response {
    let side = ui.spacing().interact_size.y;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    crate::widgets::focus_ring(ui, &resp, p);
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.1);
        let corner = CornerRadius::same(crate::theme::radius::ROW);
        if on {
            ui.painter().rect_filled(rect, corner, p.selection);
        } else if hover > 0.0 {
            ui.painter().rect_filled(rect, corner, p.hover.gamma_multiply(hover));
        }
        let color = if on || resp.hovered() { p.text } else { p.dim };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, prop(16.0), color);
    }
    tooltip(resp, name, tip, p)
}

/// A toolbar button showing only an icon: no fill or edge until the pointer is over it, and
/// the accent, faint, while it's switched on.
pub fn tool_button(ui: &mut Ui, glyph: &str, tint: Color32, name: &str, tip: &str, on: bool, p: &Palette) -> Response {
    let side = ui.spacing().interact_size.y;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.1);
        let corner = CornerRadius::same(crate::theme::radius::ROW);
        if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, corner, p.button_hover);
        } else if on {
            ui.painter().rect_filled(rect, corner, p.accent_soft());
        } else if hover > 0.0 {
            ui.painter().rect_filled(rect, corner, p.bar_hover().gamma_multiply(hover));
        }
        let color = if on { crate::theme::readable(p.accent, p.text, p.accent_soft(), 3.0) } else if resp.hovered() { p.text } else { tint };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, prop(16.0), color);
        crate::widgets::focus_ring(ui, &resp, p);
    }
    tooltip(resp, name, tip, p)
}

/// A button with a coloured icon and text, named by the text alone. `primary` fills
/// it with the accent, for when there's work waiting behind it.
pub fn icon_text_button(ui: &mut Ui, glyph: &str, tint: Color32, text: &str, tip: &str, primary: bool, p: &Palette) -> Response {
    let (icon, label) = if primary {
        (RichText::new(glyph).color(p.on_accent), RichText::new(text).color(p.on_accent).strong())
    } else {
        (RichText::new(glyph).color(tint), RichText::new(text))
    };
    let mut button = egui::Button::new((icon, label));
    if primary {
        button = button.fill(p.accent).stroke(Stroke::new(1.0, p.accent));
    }
    let resp = ui.add(button);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    if tip.is_empty() { resp } else { tooltip(resp, text, tip, p) }
}

/// An [`icon_text_button`] for an action that can be under way, such as Fetch. While it is, the
/// button is off and says so: a spinner for the icon and `doing` with git's percentage, with a bar
/// along its foot for how far along it is; or an hourglass and "queued" while it waits its turn.
/// Hovering it says what git last said. Pressing it again can't start a second one.
#[allow(clippy::too_many_arguments)]
pub fn action_button(ui: &mut Ui, glyph: &str, tint: Color32, text: &str, doing: &str, tip: &str, primary: bool, busy: Option<&crate::data::Busy>, line: Option<&str>, p: &Palette) -> Response {
    use crate::data::Busy;
    let Some(busy) = busy else {
        return icon_text_button(ui, glyph, tint, text, tip, primary, p);
    };
    let (label, percent) = match busy {
        Busy::Running(Some(pr)) => (format!("{doing} {}%", pr.percent), Some(pr.percent)),
        Busy::Running(None) => (format!("{doing}…"), None),
        Busy::Queued => (format!("{text} queued"), None),
    };
    // Room for the spinner where the icon goes, so the text doesn't move when it ends.
    let icon = if matches!(busy, Busy::Queued) { RichText::new(icon::HOURGLASS_MEDIUM).color(p.dim) } else { RichText::new(icon::CIRCLE).color(Color32::TRANSPARENT) };
    let why = match (busy, line) {
        (Busy::Queued, _) => format!("{text} waits for what's running ahead of it."),
        (_, Some(l)) => format!("{doing}: {l}"),
        (_, None) => format!("{doing}…"),
    };
    let resp = ui.add_enabled(false, egui::Button::new((icon, RichText::new(&label)))).on_disabled_hover_text(why);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, false, &label));
    if matches!(busy, Busy::Running(_)) {
        let side = 12.0;
        let at = Rect::from_center_size(egui::pos2(resp.rect.left() + ui.spacing().button_padding.x + side / 2.0 + 1.0, resp.rect.center().y), egui::vec2(side, side));
        egui::Spinner::new().size(side).color(tint).paint_at(ui, at);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
    if let Some(pct) = percent {
        let r = resp.rect.shrink2(egui::vec2(3.0, 0.0));
        let bar = Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 3.0), egui::pos2(r.left() + r.width() * f32::from(pct) / 100.0, r.bottom() - 1.0));
        ui.painter().rect_filled(bar, 1.0, tint);
    }
    resp
}

// ---- titlebar ----------------------------------------------------------------

/// Everything in the bar that isn't a widget moves the window. Call this first, so
/// widgets added afterwards sit on top of it.
pub fn drag_region(ui: &mut Ui) {
    let resp = ui.interact(ui.max_rect(), ui.scope_id().with("window-drag"), Sense::click_and_drag());
    if resp.double_clicked() {
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    // macOS has no window menu on its title bars.
    if !NATIVE_CONTROLS {
        resp.context_menu(window_menu);
    }
}

const REPO_TAB_CLOSE: f32 = 20.0;

/// What a repository's tab takes around its name.
fn repo_tab_chrome(dirty: bool) -> f32 {
    12.0 + if dirty { 11.0 } else { 0.0 } + 4.0 + REPO_TAB_CLOSE + 6.0
}

/// How wide a repository's tab is with its whole name showing.
pub fn repo_tab_width(ui: &Ui, name: &str, dirty: bool) -> f32 {
    ui.painter().layout_no_wrap(name.to_string(), prop(12.5), Color32::WHITE).size().x + repo_tab_chrome(dirty)
}

/// Which tabs fit in `room`, and the widest any may be. They shrink before any goes in the
/// overflow list, and the one in use is always among those showing.
pub fn fit_tabs(natural: &[f32], room: f32, active: usize) -> (Vec<usize>, f32) {
    if natural.iter().sum::<f32>() <= room {
        return ((0..natural.len()).collect(), f32::INFINITY);
    }
    let fit = ((room / MIN_REPO_TAB).floor() as usize).max(1);
    if fit >= natural.len() {
        // The narrow ones keep their width and the wide ones share what's left.
        let mut widths: Vec<f32> = natural.to_vec();
        widths.sort_by(f32::total_cmp);
        let (mut left, mut count, mut cap) = (room, widths.len(), room / widths.len() as f32);
        for w in widths {
            if w > cap {
                break;
            }
            left -= w;
            count -= 1;
            cap = left / count.max(1) as f32;
        }
        return ((0..natural.len()).collect(), cap);
    }
    let mut shown: Vec<usize> = (0..fit).collect();
    if active >= fit {
        shown[fit - 1] = active;
    }
    (shown, room / fit as f32)
}

#[cfg(test)]
#[test]
fn tabs_shrink_then_overflow_and_the_active_one_stays() {
    let wide = [300.0; 9];
    let (shown, cap) = fit_tabs(&wide[..2], 1000.0, 0);
    assert_eq!((shown.len(), cap), (2, f32::INFINITY));
    let (shown, cap) = fit_tabs(&wide[..4], 800.0, 0);
    assert_eq!((shown.len(), cap), (4, 200.0));
    // One short tab keeps what it needs.
    let (shown, cap) = fit_tabs(&[100.0, 500.0, 500.0], 700.0, 0);
    assert_eq!((shown.len(), cap), (3, 300.0));
    let (shown, _) = fit_tabs(&wide, 500.0, 8);
    assert_eq!(shown, vec![0, 1, 2, 3, 8]);
}

/// The palette's place in the title bar, looking like the search box it is.
pub fn command_field(ui: &mut Ui, width: f32, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Command palette"));
    if ui.is_rect_visible(rect) {
        let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.1);
        let fill = crate::theme::over(p.bar_hover().gamma_multiply(0.6 + 0.4 * hover), p.bg);
        let corner = CornerRadius::same(crate::theme::radius::ROW);
        ui.painter().rect_filled(rect, corner, fill);
        ui.painter().text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, icon::MAGNIFYING_GLASS, prop(13.0), p.dim);
        ui.painter().text(rect.left_center() + vec2(29.0, 0.0), Align2::LEFT_CENTER, "Search or run a command", prop(12.5), p.dim);
        key_badge(ui, rect.right_center() - vec2(6.0, 0.0), &palette_keys(), p);
        crate::widgets::focus_ring(ui, &resp, p);
    }
    tooltip(resp, "Command palette", "Every command, branch and file", p)
}

/// The palette's keys as this platform writes them.
fn palette_keys() -> String {
    if cfg!(target_os = "macos") { "\u{2318}P".to_string() } else { "Ctrl+P".to_string() }
}

/// A key, or keys, in a small box, its right end at `right`. Returns how wide it is.
pub fn key_badge(ui: &Ui, right: Pos2, keys: &str, p: &Palette) -> f32 {
    let g = ui.painter().layout_no_wrap(keys.to_string(), prop(11.0), p.faint);
    let size = vec2(g.size().x + 10.0, 18.0);
    let r = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    ui.painter().rect(r, CornerRadius::same(4), crate::theme::over(p.panel2.gamma_multiply(0.7), p.bg), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, p.faint);
    size.x
}

/// One open repository in the titlebar. Returns whether its close button was clicked.
pub fn repo_tab(ui: &mut Ui, name: &str, dirty: bool, selected: bool, path: &str, cap: f32, p: &Palette) -> (Response, bool) {
    const PAD: f32 = (TITLE_BAR_HEIGHT - 26.0) / 2.0;
    const CLOSE: f32 = REPO_TAB_CLOSE;
    let color = if selected { p.text } else { p.dim };
    let room = (cap - repo_tab_chrome(dirty)).max(16.0);
    // Cut in the middle: repositories often differ only at the end of their names.
    let natural = ui.painter().layout_no_wrap(name.to_string(), prop(12.5), color).size().x;
    let shown = if natural > room { crate::widgets::middle_elided(name, ((room / natural) * name.chars().count() as f32) as usize) } else { name.to_string() };
    let mut job = egui::text::LayoutJob::simple_singleline(shown, prop(12.5), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let galley = ui.painter().layout_job(job);
    let width = galley.size().x + repo_tab_chrome(dirty);
    let (outer, resp) = ui.allocate_exact_size(vec2(width, TITLE_BAR_HEIGHT), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    crate::widgets::focus_ring(ui, &resp, p);
    // A rounded tile in the bar: raised for the one in use, a faint fill under the pointer.
    let rect = outer.shrink2(vec2(1.0, PAD));
    let close_rect = Rect::from_center_size(pos2(rect.right() - 6.0 - CLOSE / 2.0, rect.center().y), vec2(CLOSE, CLOSE));
    let close = ui.interact(close_rect, resp.id.with("close"), Sense::click());
    close.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Close {name}")));
    let hovered = ui.rect_contains_pointer(rect);
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), hovered, 0.1);
    let corners = CornerRadius::same(crate::theme::radius::ROW);
    if selected {
        ui.painter().rect(rect, corners, p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        let line = Rect::from_min_size(pos2(rect.left() + 10.0, rect.bottom() - 2.0), vec2(rect.width() - 20.0, 2.0));
        ui.painter().rect_filled(line, 1.0, p.accent);
    } else if hover > 0.0 {
        ui.painter().rect_filled(rect, corners, p.bar_hover().gamma_multiply(hover));
    }
    let mut x = rect.left() + 12.0;
    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley.clone(), color);
    x += galley.size().x;
    if dirty {
        ui.painter().circle_filled(pos2(x + 7.0, rect.center().y), 2.5, p.warn);
    }
    if hovered || selected {
        if close.hovered() {
            ui.painter().rect_filled(close_rect, 3.0, p.panel2);
        }
        ui.painter().text(close_rect.center(), Align2::CENTER_CENTER, icon::X, prop(11.0), if close.hovered() { p.text } else { p.faint });
    }
    let clicked = close.clicked();
    let hover = if dirty { format!("{path}\nHas uncommitted changes") } else { path.to_string() };
    (resp.on_hover_text(hover), clicked)
}

#[derive(Clone, Copy)]
enum Control {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn control(ui: &mut Ui, kind: Control, name: &str, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(CONTROL_WIDTH, TITLE_BAR_HEIGHT), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    crate::widgets::focus_ring(ui, &resp, p);
    let ctx = ui.ctx().clone();
    let (focused, floating) = ctx.input(|i| (i.viewport().focused.unwrap_or(true), !i.viewport().maximized.unwrap_or(false) && !i.viewport().fullscreen.unwrap_or(false)));
    let hover = ctx.animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.1);
    let pressed = resp.is_pointer_button_down_on();
    let close = matches!(kind, Control::Close);
    // The close button's corner follows the window's when Windows rounds it.
    let corner = if close && floating && rect.right() >= ctx.content_rect().right() - 0.5 && is_windows_11() { CornerRadius { ne: WIN11_CORNER, ..CornerRadius::ZERO } } else { CornerRadius::ZERO };
    let mut ink = if focused { p.dim } else { p.faint };
    if close {
        if pressed {
            ui.painter().rect_filled(rect, corner, CLOSE_HOVER.gamma_multiply(0.85));
            ink = Color32::WHITE;
        } else if hover > 0.0 {
            ui.painter().rect_filled(rect, corner, CLOSE_HOVER.gamma_multiply(hover));
            ink = crate::theme::mix_colors(ink, Color32::WHITE, hover);
        }
    } else if pressed {
        ui.painter().rect_filled(rect, corner, p.button_hover);
        ink = p.text;
    } else if hover > 0.0 {
        ui.painter().rect_filled(rect, corner, p.bar_hover().gamma_multiply(hover));
        ink = crate::theme::mix_colors(ink, p.text, hover);
    }
    paint_control_glyph(ui.painter(), kind, rect.center(), ink, ctx.pixels_per_point());
    resp
}

/// Windows 11's caption glyphs, ten points across, with strokes a whole number of pixels wide
/// on pixel centres, so they're sharp at any display scale.
fn paint_control_glyph(painter: &egui::Painter, kind: Control, center: Pos2, color: Color32, ppp: f32) {
    let px = 1.0 / ppp;
    let stroke = Stroke::new(ppp.round().max(1.0) * px, color);
    let snap = |v: f32| ((v * ppp).floor() + 0.5) / ppp;
    let c = pos2(snap(center.x), snap(center.y));
    const R: f32 = 5.0;
    match kind {
        Control::Minimize => {
            painter.line_segment([pos2(c.x - R, c.y), pos2(c.x + R, c.y)], stroke);
        }
        Control::Maximize => {
            painter.rect_stroke(Rect::from_center_size(c, vec2(2.0 * R, 2.0 * R)), 1.0, stroke, egui::StrokeKind::Middle);
        }
        Control::Restore => {
            let front = Rect::from_min_max(pos2(c.x - R, c.y - R + 2.0), pos2(c.x + R - 2.0, c.y + R));
            painter.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle);
            // Only the top and right edges of the window behind show.
            painter.line_segment([pos2(c.x - R + 2.0, c.y - R), pos2(c.x + R, c.y - R)], stroke);
            painter.line_segment([pos2(c.x + R, c.y - R), pos2(c.x + R, c.y + R - 2.0)], stroke);
        }
        Control::Close => {
            painter.line_segment([pos2(c.x - R, c.y - R), pos2(c.x + R, c.y + R)], stroke);
            painter.line_segment([pos2(c.x - R, c.y + R), pos2(c.x + R, c.y - R)], stroke);
        }
    }
}

/// How much of the title bar's right end the window controls take: none on macOS, where the
/// system's are at the left.
pub fn window_controls_width() -> f32 {
    if NATIVE_CONTROLS { 0.0 } else { CONTROL_WIDTH * 3.0 }
}

/// The window menu, for a right-click on the title bar: what the system's would have.
pub fn window_menu(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let item = |ui: &mut Ui, glyph: &str, text: &str, enabled: bool, why: &str| ui.add_enabled(enabled, egui::Button::new((RichText::new(glyph), RichText::new(text))).frame_when_inactive(false).min_size(vec2(180.0, 0.0))).on_disabled_hover_text(why).clicked();
    if item(ui, icon::ARROWS_IN_SIMPLE, "Restore", maximized, "The window isn't maximized.") {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        ui.close();
    }
    if item(ui, icon::MINUS, "Minimize", true, "") {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        ui.close();
    }
    if item(ui, icon::ARROWS_OUT_SIMPLE, "Maximize", !maximized, "The window is maximized already.") {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        ui.close();
    }
    ui.separator();
    if item(ui, icon::X, "Close", true, "") {
        ctx.send_viewport_cmd(ViewportCommand::Close);
        ui.close();
    }
}

/// Minimize, maximize and close, for a right-to-left layout. macOS has its own.
pub fn window_controls(ui: &mut Ui, p: &Palette) {
    if NATIVE_CONTROLS {
        return;
    }
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    ui.spacing_mut().item_spacing.x = 0.0;
    if control(ui, Control::Close, "Close window", p).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    let kind = if maximized { Control::Restore } else { Control::Maximize };
    if control(ui, kind, if maximized { "Restore window" } else { "Maximize window" }, p).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    if control(ui, Control::Minimize, "Minimize window", p).clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

/// The titlebar of a helper window: logo, what it's for, and window controls.
/// Prompts pass `compact`, which leaves only the close button.
pub fn helper_title_bar(ui: &mut Ui, title: &str, compact: bool, p: &Palette) {
    drag_region(ui);
    let inset = leading_inset(ui.ctx());
    ui.horizontal(|ui| {
        ui.add_space(9.0 + inset);
        let (rect, _) = ui.allocate_exact_size(vec2(20.0, TITLE_BAR_HEIGHT), Sense::hover());
        paint_logo(ui.painter(), Rect::from_center_size(rect.center(), vec2(18.0, 18.0)));
        ui.add_space(4.0);
        // Not a widget that takes clicks, so the window can be dragged by its title.
        let (rect, _) = ui.allocate_exact_size(vec2(0.0, TITLE_BAR_HEIGHT), Sense::hover());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, title, prop(12.5), p.dim);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if compact && !NATIVE_CONTROLS {
                ui.spacing_mut().item_spacing.x = 0.0;
                if control(ui, Control::Close, "Close window", p).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            } else {
                window_controls(ui, p);
            }
        });
    });
}

/// The side or corner of a window `size` that `pos` is resizing from, if any.
pub fn resize_direction(pos: Pos2, size: egui::Vec2) -> Option<ResizeDirection> {
    let near = |d: f32, range: f32| d >= 0.0 && d <= range;
    let (l, r, t, b) = (pos.x, size.x - pos.x, pos.y, size.y - pos.y);
    let (cl, cr, ct, cb) = (near(l, RESIZE_CORNER), near(r, RESIZE_CORNER), near(t, RESIZE_CORNER), near(b, RESIZE_CORNER));
    let (el, er, et, eb) = (near(l, RESIZE_EDGE), near(r, RESIZE_EDGE), near(t, RESIZE_EDGE), near(b, RESIZE_EDGE));
    Some(match () {
        () if (et && cl) || (el && ct) => ResizeDirection::NorthWest,
        () if (et && cr) || (er && ct) => ResizeDirection::NorthEast,
        () if (eb && cl) || (el && cb) => ResizeDirection::SouthWest,
        () if (eb && cr) || (er && cb) => ResizeDirection::SouthEast,
        () if et => ResizeDirection::North,
        () if eb => ResizeDirection::South,
        () if el => ResizeDirection::West,
        () if er => ResizeDirection::East,
        () => return None,
    })
}

/// Resizing from the window's edges, and its outline. Call this after everything
/// else has been drawn, so the cursor it sets wins.
pub fn window_edges(ctx: &egui::Context, p: &Palette) {
    if NATIVE_CONTROLS {
        return;
    }
    let (maximized, fullscreen) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false)));
    if maximized || fullscreen {
        return;
    }
    let screen = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("window-outline"));
    // Round like the corners Windows 11 clips the window to, and stronger while it's in front.
    let corner = if is_windows_11() { CornerRadius::same(WIN11_CORNER) } else { CornerRadius::ZERO };
    let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    ctx.layer_painter(layer).rect_stroke(screen, corner, Stroke::new(1.0, if focused { p.button_border } else { p.border }), egui::StrokeKind::Inside);

    let (pos, pressed, busy) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.any_down() && !i.pointer.primary_pressed()));
    if busy {
        return;
    }
    let Some(dir) = pos.and_then(|at| resize_direction(at - screen.min.to_vec2(), screen.size())) else { return };
    ctx.set_cursor_icon(match dir {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    });
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// Gives the undecorated window the rounded corners and shadow Windows gives others.
/// Older versions of Windows ignore the corner request, which is harmless.
#[cfg(windows)]
pub fn native_window_style(window: &impl raw_window_handle::HasWindowHandle) {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
    use windows_sys::Win32::UI::Controls::MARGINS;
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let hwnd = h.hwnd.get() as *mut core::ffi::c_void;
    let corner = DWMWCP_ROUND;
    // A one-pixel margin is what makes DWM draw a shadow; the app paints over it.
    let margins = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 1 };
    // SAFETY: `hwnd` is this app's live window and both pointers outlive the calls.
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const corner).cast(), size_of_val(&corner) as u32);
        DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

/// The renderer's setup. On Windows, wgpu's OpenGL backend is left out unless `WGPU_BACKEND`
/// asks for it. Just being there, it starts a thread with a hidden window that never reads its
/// messages; a keyboard-layout switch sends every window of the process a message and waits for
/// the answer, so the app hung at the first switch, with every key after it lost. DirectX 12
/// (with its software adapter where there's no GPU) and Vulkan draw the app as well.
pub fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    #[allow(unused_mut)]
    let mut config = eframe::egui_wgpu::WgpuConfiguration::default();
    #[cfg(windows)]
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(new) = &mut config.wgpu_setup {
        new.instance_descriptor.backends = windows_backends(eframe::wgpu::Backends::from_env());
    }
    config
}

/// What `WGPU_BACKEND` names, or the primary backends: DirectX 12 and Vulkan on Windows.
pub fn windows_backends(from_env: Option<eframe::wgpu::Backends>) -> eframe::wgpu::Backends {
    from_env.unwrap_or(eframe::wgpu::Backends::PRIMARY)
}

// ---- the rail ----------------------------------------------------------------

pub struct RailItem {
    pub glyph: &'static str,
    pub name: &'static str,
    pub tip: &'static str,
    pub make: fn() -> Tab,
    pub is: fn(&Tab) -> bool,
}

macro_rules! item {
    ($glyph:ident, $name:literal, $tip:literal, $make:expr, $var:ident) => {
        RailItem { glyph: icon::$glyph, name: $name, tip: $tip, make: $make, is: |t| matches!(t, Tab::$var(_)) }
    };
}

/// Views grouped by what you're doing, most used first. The separators matter:
/// 24 unmarked icons would be hard to scan.
pub fn rail_top() -> [&'static [RailItem]; 4] {
    static WORK: [RailItem; 7] = [
        item!(HOUSE, "Home", "Overview and start work", Tab::home, Home),
        item!(GIT_FORK, "Graph", "Commit graph", Tab::graph, Graph),
        item!(NOTE_PENCIL, "Changes", "Stage and commit", Tab::changes, Changes),
        item!(CODE, "Editor", "IDE mode: a click in the Files tree opens the file for editing. Click to turn it on or off (Ctrl+Shift+E).", || Tab::Editor(Box::default()), Editor),
        item!(MAGNIFYING_GLASS, "Search", "Search and compare", || Tab::Search(Box::default()), Search),
        item!(ROCKET_LAUNCH, "Launchpad", "Pull requests and issues", || Tab::Launchpad(Box::default()), Launchpad),
        item!(FOLDERS, "Folders", "Every repository in a folder: status, fetch, pull and push", || Tab::Folders(Box::default()), Folders),
    ];
    static TEAM: [RailItem; 3] = [
        item!(TREE_STRUCTURE, "Worktrees", "Manage worktrees", || Tab::Worktrees(Box::default()), Worktrees),
        item!(ROBOT, "Agents", "Coding-agent sessions in these worktrees", || Tab::Agents(Box::default()), Agents),
        item!(LIST_CHECKS, "Review", "Review changes with a checklist and notes", || Tab::Review(Box::default()), Review),
    ];
    static HISTORY: [RailItem; 5] = [
        item!(CLOCK_COUNTER_CLOCKWISE, "Reflog", "Recover lost work", || Tab::Reflog(Box::default()), Reflog),
        item!(LIST_NUMBERS, "Rebase", "Interactive rebase", || Tab::rebase(None), Rebase),
        item!(BUG_BEETLE, "Bisect", "Find a regression", || Tab::Bisect(Box::default()), Bisect),
        item!(FILE_ARROW_DOWN, "Patches", "Saved patches", || Tab::Patches(Box::default()), Patches),
        item!(STACK, "Composer", "Split work into commits", || Tab::Composer(Box::default()), Composer),
    ];
    static INSIGHT: [RailItem; 4] = [
        item!(CHART_SCATTER, "Visual", "Visual history of the repository, a folder, or a file", || Tab::visual(""), Visual),
        item!(SQUARES_FOUR, "Treemap", "Files by size or recent activity", || Tab::Treemap(Box::default()), Treemap),
        item!(USERS_THREE, "Contributors", "People and activity", || Tab::Contributors(Box::default()), Contributors),
        item!(HEARTBEAT, "Health", "How well this repository is tuned", || Tab::Health(Box::default()), Health),
    ];
    [&WORK, &TEAM, &HISTORY, &INSIGHT]
}

/// Pinned to the bottom of the rail, like settings in an editor.
pub fn rail_bottom() -> &'static [RailItem] {
    static BOTTOM: [RailItem; 5] = [
        item!(WRENCH, "Tools", "Submodules, hooks, LFS, clean", || Tab::Tools(Box::default()), Tools),
        item!(SLIDERS_HORIZONTAL, "Config", "Git configuration", || Tab::Config(Box::default()), Config),
        item!(KEY, "Credentials", "Tokens and SSH keys", || Tab::Credentials(Box::default()), Credentials),
        item!(TERMINAL_WINDOW, "Console", "Command log", || Tab::Console(Box::default()), Console),
        item!(GEAR_SIX, "Settings", "Preferences", || Tab::Settings(Box::default()), Settings),
    ];
    &BOTTOM
}

/// The icon of a tab's kind: the rail's for the views on it, and one of their own for files,
/// diffs and the other views that open from something else.
pub fn tab_glyph(tab: &Tab) -> &'static str {
    if let Some(item) = rail_top().into_iter().flatten().chain(rail_bottom()).find(|i| (i.is)(tab)) {
        return item.glyph;
    }
    match tab {
        Tab::File(_) => icon::FILE_TEXT,
        Tab::Diff(_) => icon::GIT_DIFF,
        Tab::Merge(_) => icon::GIT_MERGE,
        Tab::History(_) => icon::CLOCK,
        Tab::PullRequest(_) => icon::GIT_PULL_REQUEST,
        Tab::Tree(_) => icon::FOLDER_OPEN,
        Tab::Grep(_) => icon::FILE_SEARCH,
        Tab::Prune(_) => icon::BROOM,
        Tab::StashHunks(_) => icon::ARCHIVE,
        _ => icon::SQUARE,
    }
}

/// One hue per rail group, drawn from the palette's fixed order.
fn group_tint(group: usize, p: &Palette) -> Color32 {
    // These are graphics on the rail's background, which need 3:1.
    crate::theme::readable(p.series[[0, 2, 3, 6][group % 4]], p.text, p.bg, 3.0)
}

pub fn rail_width(labels: bool) -> f32 {
    if labels { RAIL_LABELLED_WIDTH } else { RAIL_WIDTH }
}

fn rail_button(ui: &mut Ui, item: &RailItem, tint: Color32, active: bool, labels: bool, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(rail_width(labels), RAIL_ITEM), Sense::click());
    let name = crate::i18n::t(item.name);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let tile = rect.shrink2(vec2(6.0, 2.0));
        let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.1);
        let corner = CornerRadius::same(crate::theme::radius::ROW);
        if active {
            ui.painter().rect_filled(tile, corner, crate::theme::over(tint.gamma_multiply(if p.dark { 0.18 } else { 0.14 }), p.bg));
            let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 9.0), vec2(3.0, RAIL_ITEM - 18.0));
            ui.painter().rect_filled(bar, CornerRadius { nw: 0, sw: 0, ne: 2, se: 2 }, tint);
        } else if hover > 0.0 {
            ui.painter().rect_filled(tile, corner, p.bar_hover().gamma_multiply(hover));
        }
        // Quiet until it's the view in front, which takes its group's colour.
        let color = if active { tint } else { crate::theme::mix_colors(p.dim, p.text, hover) };
        if labels {
            ui.painter().text(pos2(rect.left() + RAIL_WIDTH / 2.0, rect.center().y), Align2::CENTER_CENTER, item.glyph, prop(20.0), color);
            let ink = if active || resp.hovered() { p.text } else { p.dim };
            ui.painter().with_clip_rect(rect).text(pos2(rect.left() + RAIL_WIDTH - 2.0, rect.center().y), Align2::LEFT_CENTER, name, prop(12.5), ink);
        } else {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, item.glyph, prop(20.0), color);
        }
        crate::widgets::focus_ring(ui, &resp, p);
    }
    tooltip(resp, name, item.tip, p)
}

/// Names for the groups in the More list, in `rail_top`'s order.
const MORE_GROUPS: [&str; 4] = ["Work", "Together", "History", "Insight"];

/// From the bottom of the rail, what stays when the rest go in More.
const KEPT_ON_RAIL: [&str; 2] = ["Console", "Settings"];

/// Where each view goes: on the rail, or behind More. Built from the settings each frame.
pub struct RailPlaces<'a> {
    /// Every view on the rail, rather than the first group and a More list.
    pub full: bool,
    /// Taken from More and given a place on the rail.
    pub pinned: &'a [String],
    /// Taken off the rail, so in More.
    pub hidden: &'a [String],
}

impl RailPlaces<'_> {
    /// Whether this view is on the rail before anyone pins or removes anything.
    fn by_default(&self, item: &RailItem) -> bool {
        self.full || rail_top()[0].iter().any(|i| i.name == item.name) || KEPT_ON_RAIL.contains(&item.name)
    }

    pub fn on_rail(&self, item: &RailItem) -> bool {
        // Settings can't go: it's where the rest are brought back from when More is empty.
        let named = |list: &[String]| list.iter().any(|n| n == item.name);
        item.name == "Settings" || ((self.by_default(item) || named(self.pinned)) && !named(self.hidden))
    }

    /// Changes the settings to put a view on the rail or take it off. Only one of the two
    /// lists ever names a view: pinned for one that isn't there by default, hidden for one
    /// that is. So switching "All views" on and off keeps what was chosen for each.
    pub fn set(name: &str, on: bool, pinned: &mut Vec<String>, hidden: &mut Vec<String>) {
        let Some(item) = rail_top().into_iter().flatten().chain(rail_bottom()).find(|i| i.name == name) else { return };
        let default = rail_top()[0].iter().any(|i| i.name == item.name) || KEPT_ON_RAIL.contains(&item.name);
        pinned.retain(|n| n != name);
        hidden.retain(|n| n != name);
        if on && !default {
            pinned.push(name.to_string());
        } else if !on {
            hidden.push(name.to_string());
        }
    }
}

/// What a click on the rail asks for.
pub enum RailEvent {
    /// Open this view; `true` when it came from the More list.
    Open(Tab, bool),
    /// Put this view on the rail, or take it off.
    Place(&'static str, bool),
    /// The Editor item: IDE mode on or off. Editing is a way of working rather than a view,
    /// and an empty editor tab said nothing about how to open a file in it.
    IdeMode,
}

/// The rail item that switches IDE mode rather than opening a view.
pub const IDE_ITEM: &str = "Editor";

fn click_event(item: &RailItem, from_more: bool) -> RailEvent {
    if item.name == IDE_ITEM { RailEvent::IdeMode } else { RailEvent::Open((item.make)(), from_more) }
}

/// The views that sit behind the More button, grouped as on the rail, each with a pin.
fn more_list(ui: &mut Ui, places: &RailPlaces, is_focused: &dyn Fn(&RailItem) -> bool, p: &Palette) -> Option<RailEvent> {
    let mut event = None;
    let pin = crate::i18n::t("Pin to rail");
    let mut entry = |ui: &mut Ui, item: &'static RailItem, tint: Color32| {
        let name = crate::i18n::t(item.name);
        ui.horizontal(|ui| {
            // The space left over goes after the name, so the icons and names line up in columns.
            let r = ui.add(egui::Button::new((RichText::new(item.glyph).size(15.0).color(tint), RichText::new(name), egui::Atom::grow())).gap(8.0).selected(is_focused(item)).frame_when_inactive(false).min_size(vec2(164.0, 0.0)));
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            let r = r.on_hover_text(item.tip);
            r.context_menu(|ui| {
                if ui.button(pin).clicked() {
                    event = Some(RailEvent::Place(item.name, true));
                }
            });
            if r.clicked() {
                event = Some(click_event(item, true));
                ui.close();
            }
            let b = ui.add(egui::Button::new(RichText::new(icon::PUSH_PIN).color(p.faint)).frame_when_inactive(false));
            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{pin}: {name}")));
            if b.on_hover_text(pin).clicked() {
                event = Some(RailEvent::Place(item.name, true));
            }
        });
    };
    let mut first = true;
    let mut heading = |ui: &mut Ui, title: &str| {
        if !std::mem::take(&mut first) {
            ui.separator();
        }
        ui.label(RichText::new(crate::i18n::t(title)).small().color(p.dim));
    };
    for (i, group) in rail_top().into_iter().enumerate() {
        let off: Vec<&'static RailItem> = group.iter().filter(|it| !places.on_rail(it)).collect();
        if off.is_empty() {
            continue;
        }
        heading(ui, MORE_GROUPS[i]);
        for item in off {
            entry(ui, item, group_tint(i, p));
        }
    }
    let off: Vec<&'static RailItem> = rail_bottom().iter().filter(|it| !places.on_rail(it)).collect();
    if !off.is_empty() {
        heading(ui, "Repository");
        for item in off {
            entry(ui, item, p.dim);
        }
    }
    event
}

/// A rail icon's right-click menu, for taking it off the rail.
fn rail_menu(resp: &Response, item: &'static RailItem, event: &mut Option<RailEvent>) {
    if item.name == "Settings" {
        return;
    }
    resp.context_menu(|ui| {
        if ui.button(crate::i18n::t("Remove from rail")).clicked() {
            *event = Some(RailEvent::Place(item.name, false));
        }
    });
}

/// One icon on the rail, with its menu.
fn rail_entry(ui: &mut Ui, item: &'static RailItem, tint: Color32, is_focused: &dyn Fn(&RailItem) -> bool, labels: bool, p: &Palette, event: &mut Option<RailEvent>) {
    let resp = rail_button(ui, item, tint, is_focused(item), labels, p);
    rail_menu(&resp, item, event);
    if resp.clicked() {
        *event = Some(click_event(item, false));
    }
}

/// The views rail. `is_focused` lights up the icon of the tab in front. Views not on it are
/// in the More list, where each can be pinned; a right-click takes one off again. The top
/// part scrolls if the window is too short. With `labels`, each has its name beside it.
pub fn rail(ui: &mut Ui, is_focused: &dyn Fn(&RailItem) -> bool, places: &RailPlaces, labels: bool, p: &Palette) -> Option<RailEvent> {
    let mut event = None;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let bottom: Vec<&'static RailItem> = rail_bottom().iter().filter(|i| places.on_rail(i)).collect();
    let pinned = bottom.len() as f32 * RAIL_ITEM + 9.0;
    let height = (ui.available_height() - pinned).max(RAIL_ITEM);
    let groups: Vec<(usize, Vec<&'static RailItem>)> = rail_top().into_iter().enumerate().map(|(i, g)| (i, g.iter().filter(|it| places.on_rail(it)).collect::<Vec<_>>())).filter(|(_, g)| !g.is_empty()).collect();
    let off: Vec<&'static RailItem> = rail_top().into_iter().flatten().chain(rail_bottom()).filter(|i| !places.on_rail(i)).collect();
    let show_more = !off.is_empty();
    ui.allocate_ui_with_layout(vec2(rail_width(labels), height), egui::Layout::top_down(egui::Align::Min), |ui| {
        let content = groups.iter().map(|(_, g)| g.len() as f32 * RAIL_ITEM + 9.0).sum::<f32>() + if show_more { RAIL_ITEM } else { 0.0 };
        let area = egui::ScrollArea::vertical().id_salt("rail").max_height(height).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.add_space(4.0);
            for (n, (i, group)) in groups.iter().enumerate() {
                if n > 0 {
                    separator(ui, labels, p);
                }
                for item in group {
                    rail_entry(ui, item, group_tint(*i, p), is_focused, labels, p, &mut event);
                }
            }
            if show_more {
                let hidden_on = off.iter().any(|i| is_focused(i));
                let more = RailItem { glyph: icon::DOTS_THREE_CIRCLE, name: "More", tip: "Every other view. Pin one to keep it on the rail.", make: Tab::home, is: |_| false };
                let resp = rail_button(ui, &more, p.dim, hidden_on, labels, p);
                egui::Popup::menu(&resp).align(egui::RectAlign::RIGHT_START).show(|ui| {
                    if let Some(e) = more_list(ui, places, is_focused, p) {
                        event = Some(e);
                    }
                });
            }
        });
        // With no scroll bar, this says there's more below when the window is short.
        if content > height && area.state.clamped_offset().y + height < content - 1.0 {
            let r = area.inner_rect;
            let fade = Rect::from_min_max(pos2(r.left(), r.bottom() - 14.0), r.max);
            ui.painter().rect_filled(fade, 0.0, p.bg);
            ui.painter().text(fade.center(), Align2::CENTER_CENTER, icon::CARET_DOWN, prop(11.0), p.dim);
        }
    });
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.add_space(4.0);
        for item in bottom.iter().rev() {
            rail_entry(ui, item, p.dim, is_focused, labels, p, &mut event);
        }
    });
    event
}

fn separator(ui: &mut Ui, labels: bool, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(rail_width(labels), 9.0), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment([pos2(rect.left() + 12.0, y), pos2(rect.right() - 12.0, y)], Stroke::new(1.0, p.border));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OpenGL's hidden window hung the app at a keyboard-layout switch; it stays out unless asked.
    #[test]
    fn windows_leaves_out_opengl_unless_asked() {
        use eframe::wgpu::Backends;
        let default = windows_backends(None);
        assert!(!default.contains(Backends::GL));
        assert!(default.contains(Backends::DX12) && default.contains(Backends::VULKAN));
        assert_eq!(windows_backends(Some(Backends::GL)), Backends::GL, "WGPU_BACKEND still decides");
    }

    #[test]
    fn resize_edges_and_corners() {
        let size = vec2(1000.0, 600.0);
        assert!(resize_direction(pos2(500.0, 300.0), size).is_none());
        assert_eq!(resize_direction(pos2(2.0, 300.0), size), Some(ResizeDirection::West));
        assert_eq!(resize_direction(pos2(998.0, 300.0), size), Some(ResizeDirection::East));
        assert_eq!(resize_direction(pos2(500.0, 2.0), size), Some(ResizeDirection::North));
        assert_eq!(resize_direction(pos2(500.0, 598.0), size), Some(ResizeDirection::South));
        assert_eq!(resize_direction(pos2(1.0, 1.0), size), Some(ResizeDirection::NorthWest));
        assert_eq!(resize_direction(pos2(996.0, 598.0), size), Some(ResizeDirection::SouthEast));
        assert_eq!(resize_direction(pos2(8.0, 598.0), size), Some(ResizeDirection::SouthWest));
    }

    #[test]
    fn the_icon_is_opaque_inside_and_clear_outside() {
        let i = logo_icon(32);
        assert_eq!(i.rgba.len(), 32 * 32 * 4);
        let alpha = |x: usize, y: usize| i.rgba[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "corner");
        assert_eq!(alpha(31, 31), 0, "corner");
        assert_eq!(alpha(16, 20), 255, "body");
    }

    #[test]
    fn rail_icons_are_readable_in_every_theme() {
        for t in gitem_core::settings::ThemeChoice::ALL {
            let p = Palette::get(t);
            for group in 0..4 {
                let c = crate::theme::contrast(group_tint(group, &p), p.bg);
                assert!(c >= 3.0, "{} group {group}: {c:.2}", t.name());
            }
        }
    }

    fn on(full: bool, pinned: &[String], hidden: &[String]) -> Vec<&'static str> {
        let places = RailPlaces { full, pinned, hidden };
        rail_top().into_iter().flatten().chain(rail_bottom()).filter(|i| places.on_rail(i)).map(|i| i.name).collect()
    }

    #[test]
    fn pinning_and_removing_rail_views() {
        let (mut pinned, mut hidden) = (Vec::new(), Vec::new());
        let start = on(false, &pinned, &hidden);
        assert!(start.contains(&"Graph") && start.contains(&"Console") && !start.contains(&"Reflog"));

        RailPlaces::set("Reflog", true, &mut pinned, &mut hidden);
        RailPlaces::set("Graph", false, &mut pinned, &mut hidden);
        RailPlaces::set("Console", false, &mut pinned, &mut hidden);
        let now = on(false, &pinned, &hidden);
        assert!(now.contains(&"Reflog") && !now.contains(&"Graph") && !now.contains(&"Console"), "{now:?}");
        assert_eq!((pinned.clone(), hidden.clone()), (vec!["Reflog".to_string()], vec!["Graph".to_string(), "Console".to_string()]));

        // Back where it started, with nothing left in either list.
        RailPlaces::set("Reflog", false, &mut pinned, &mut hidden);
        RailPlaces::set("Graph", true, &mut pinned, &mut hidden);
        RailPlaces::set("Console", true, &mut pinned, &mut hidden);
        RailPlaces::set("Reflog", true, &mut pinned, &mut hidden);
        RailPlaces::set("Reflog", false, &mut pinned, &mut hidden);
        assert_eq!(on(false, &pinned, &hidden).len(), start.len(), "{pinned:?} {hidden:?}");
        assert!(pinned.is_empty());
    }

    #[test]
    fn a_view_removed_with_every_view_on_still_goes_and_settings_never_does() {
        let hidden = vec!["Reflog".to_string(), "Settings".to_string()];
        let now = on(true, &[], &hidden);
        assert!(!now.contains(&"Reflog") && now.contains(&"Settings") && now.contains(&"Health"));
        RailPlaces::set("nothing by that name", true, &mut Vec::new(), &mut Vec::new());
    }

    #[test]
    fn every_view_has_a_distinct_icon() {
        let mut all: Vec<&RailItem> = rail_top().into_iter().flatten().collect();
        all.extend(rail_bottom());
        assert_eq!(all.len(), 24);
        let glyphs: std::collections::HashSet<_> = all.iter().map(|i| i.glyph).collect();
        assert_eq!(glyphs.len(), all.len());
        for i in &all {
            assert!((i.is)(&(i.make)()), "{} doesn't recognise its own tab", i.name);
        }
    }
}
