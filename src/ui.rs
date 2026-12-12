use crate::capture::{notify, save_screenshot, Rect, ScreenRecorder};
use crate::niri::OutputInfo;
use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea,
    EventControllerKey, GestureClick, GestureDrag, Image, Label, Orientation, Overlay, Revealer,
    RevealerTransitionType, Stack, StackTransitionType,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureKind {
    Screenshot,
    Record,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureShape {
    Rectangle,
    Fullscreen,
}

struct Spring {
    value: f64,
    velocity: f64,
    target: f64,
    stiffness: f64,
    damping: f64,
}

impl Spring {
    fn new(initial: f64, target: f64, stiffness: f64, damping: f64) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target,
            stiffness,
            damping,
        }
    }

    fn step(&mut self, dt: f64) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        let force = -self.stiffness * (self.value - self.target);
        let damp = -self.damping * self.velocity;
        self.velocity += (force + damp) * dt;
        self.value += self.velocity * dt;
        (self.value - self.target).abs() > 0.002 || self.velocity.abs() > 0.002
    }
}

struct OverlayState {
    kind: CaptureKind,
    shape: CaptureShape,
    dragging: bool,
    start_x: f64,
    start_y: f64,
    cur_x: f64,
    cur_y: f64,
    output_info: OutputInfo,
    frozen_capture: Option<PathBuf>,
    bg_surface: Option<cairo::ImageSurface>,
    // M3 Expressive springs for selection badge & fullscreen frame
    badge_spring: Spring,
    fullscreen_spring: Spring,
    corner_spring: Spring,
    last_draw: Instant,
}

// Material Symbols Rounded style SVG icons (light & dark variants for M3 tonal contrast)
const ICON_CAMERA_LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#cac4d0" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z"/><circle cx="12" cy="13" r="3.2"/></svg>"##;
const ICON_CAMERA_ACTIVE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#381e72" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z"/><circle cx="12" cy="13" r="3.2"/></svg>"##;
const ICON_VIDEO_LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#cac4d0" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="6" width="14" height="12" rx="3"/><path d="m16 10 5.2-3.1A.8.8 0 0 1 22 7.6v8.8a.8.8 0 0 1-1.2.7L16 14"/></svg>"##;
const ICON_VIDEO_ACTIVE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#601410" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="6" width="14" height="12" rx="3"/><path d="m16 10 5.2-3.1A.8.8 0 0 1 22 7.6v8.8a.8.8 0 0 1-1.2.7L16 14"/></svg>"##;
const ICON_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#eaddff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3a2 2 0 0 0-2 2"/><path d="M19 3a2 2 0 0 1 2 2"/><path d="M21 19a2 2 0 0 1-2 2"/><path d="M5 21a2 2 0 0 1-2-2"/><path d="M9 3h1"/><path d="M9 21h1"/><path d="M14 3h1"/><path d="M14 21h1"/><path d="M3 9v1"/><path d="M21 9v1"/><path d="M3 14v1"/><path d="M21 14v1"/></svg>"##;
const ICON_FULL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#eaddff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8V5a2 2 0 0 1 2-2h3"/><path d="M16 3h3a2 2 0 0 1 2 2v3"/><path d="M21 16v3a2 2 0 0 1-2 2h-3"/><path d="M8 21H5a2 2 0 0 1-2-2v-3"/></svg>"##;
const ICON_CHEVRON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#d0bcff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##;
const ICON_CLOSE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#cac4d0" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"##;

const CSS: &str = r#"
window.overlay-window {
    background-color: transparent;
}

/* Reset GTK default button gradients/borders */
.m3-toolbar button,
.m3-rec-bar button,
.m3-menu-card button {
    background-image: none;
    box-shadow: none;
    text-shadow: none;
    outline: none;
}

/* Material 3 Expressive Floating Toolbar (concentric: inner 20px + pad 6px = outer 26px) */
.m3-toolbar {
    background-color: #211f26;
    border-radius: 26px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    box-shadow:
        0 14px 36px rgba(0, 0, 0, 0.52),
        0 2px 8px rgba(0, 0, 0, 0.30);
    padding: 6px;
}

/* Connected Button Group (flat, same 40px height as siblings) */
.m3-connected-group {
    background-color: #141218;
    border-radius: 20px;
    padding: 0;
}

button.m3-seg-btn {
    background-color: transparent;
    border: none;
    border-radius: 20px;
    min-width: 44px;
    min-height: 40px;
    padding: 0;
    color: #cac4d0;
    font-weight: 600;
    font-size: 13.5px;
    transition:
        border-radius 220ms ease,
        background-color 180ms ease,
        color 180ms ease;
}

button.m3-seg-btn:hover {
    background-color: rgba(230, 224, 233, 0.08);
    border-radius: 14px;
}

button.m3-seg-btn:active {
    border-radius: 10px;
}

/* Expressive active pill: high-contrast M3 Primary / Error */
button.m3-seg-btn.active-screenshot {
    background-color: #d0bcff;
    color: #381e72;
    border-radius: 20px;
    padding: 0 16px;
}

button.m3-seg-btn.active-screenshot:hover {
    background-color: #decfff;
    border-radius: 14px;
}

button.m3-seg-btn.active-record {
    background-color: #f2b8b5;
    color: #601410;
    border-radius: 20px;
    padding: 0 16px;
}

button.m3-seg-btn.active-record:hover {
    background-color: #f9cdc9;
    border-radius: 14px;
}

/* Tonal Dropdown Button */
button.m3-shape-btn {
    background-color: #332f3d;
    border: none;
    border-radius: 20px;
    min-height: 40px;
    padding: 0 14px;
    color: #eaddff;
    font-size: 13.5px;
    font-weight: 600;
    transition:
        border-radius 220ms ease,
        background-color 160ms ease;
}

button.m3-shape-btn:hover {
    background-color: #423d4f;
    border-radius: 14px;
}

button.m3-shape-btn:active {
    border-radius: 10px;
}

.m3-divider {
    background-color: rgba(255, 255, 255, 0.14);
    min-width: 1px;
    min-height: 22px;
    margin: 9px 2px;
}

/* Icon Button with Expressive Shape Morphing */
button.m3-icon-btn {
    background-color: #2b2930;
    border: none;
    border-radius: 20px;
    min-width: 40px;
    min-height: 40px;
    padding: 0;
    transition:
        border-radius 200ms ease,
        background-color 160ms ease;
}

button.m3-icon-btn:hover {
    background-color: #3b3842;
    border-radius: 14px;
}

button.m3-icon-btn:active {
    background-color: #601410;
    border-radius: 10px;
}

/* Material 3 Inline Dropdown Menu Card (no separate Wayland surface -> instant open) */
.m3-menu-card {
    background-color: #2b2930;
    border-radius: 20px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    box-shadow:
        0 14px 36px rgba(0, 0, 0, 0.56),
        0 2px 8px rgba(0, 0, 0, 0.30);
    padding: 6px;
}

button.m3-menu-item {
    background-color: transparent;
    border: none;
    border-radius: 14px;
    padding: 10px 14px;
    color: #e6e0e9;
    font-size: 14px;
    font-weight: 500;
    min-width: 168px;
    transition:
        border-radius 200ms ease,
        background-color 150ms ease;
}

button.m3-menu-item:hover {
    background-color: rgba(230, 224, 233, 0.08);
}

button.m3-menu-item.selected {
    background-color: #4f378b;
    color: #eaddff;
    border-radius: 14px;
    font-weight: 600;
}

/* Bottom M3 Tonal Hint Chip */
.m3-hint-chip {
    background-color: #211f26;
    color: #e6e0e9;
    border: 1px solid #49454f;
    border-radius: 20px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.44);
    padding: 8px 20px;
    font-size: 13px;
    font-weight: 500;
}

/* Material 3 Expressive Recording Bar */
window.recording-bar-window {
    background-color: transparent;
}

.m3-rec-bar {
    background-color: #211f26;
    border: 1px solid #49454f;
    border-radius: 28px;
    box-shadow:
        0 12px 32px rgba(0, 0, 0, 0.52),
        0 2px 6px rgba(0, 0, 0, 0.30);
    padding: 6px 8px 6px 16px;
    color: #e6e0e9;
}

.rec-dot {
    background-color: #f2b8b5;
    border-radius: 999px;
    min-width: 10px;
    min-height: 10px;
    box-shadow: 0 0 10px rgba(242, 184, 181, 0.85);
    transition: opacity 280ms ease;
}

.rec-dot.dim {
    opacity: 0.30;
}

.rec-timer {
    font-family: monospace;
    font-size: 14px;
    font-weight: 700;
    color: #e6e0e9;
}

.rec-mode-label {
    font-size: 12.5px;
    font-weight: 500;
    color: #cac4d0;
}

button.m3-stop-btn {
    background-color: #f2b8b5;
    color: #601410;
    border: none;
    border-radius: 20px;
    padding: 6px 16px;
    font-size: 13px;
    font-weight: 700;
    transition:
        border-radius 200ms ease,
        background-color 150ms ease;
}

button.m3-stop-btn:hover {
    background-color: #f9cdc9;
    border-radius: 14px;
}

button.m3-stop-btn:active {
    border-radius: 10px;
}
"#;

fn install_css() {
    let provider = CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER,
        );
    }
}

fn svg_image(svg: &str, size: i32) -> Image {
    let bytes = glib::Bytes::from(svg.as_bytes());
    let stream = gtk4::gio::MemoryInputStream::from_bytes(&bytes);
    if let Ok(pixbuf) = gtk4::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        size,
        size,
        true,
        gtk4::gio::Cancellable::NONE,
    ) {
        let texture = gdk::Texture::for_pixbuf(&pixbuf);
        let img = Image::from_paintable(Some(&texture));
        img.set_pixel_size(size);
        return img;
    }
    Image::new()
}

fn load_png_as_cairo_surface(path: &Path) -> Option<cairo::ImageSurface> {
    let rgba = image::open(path).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    let raw = rgba.as_raw();
    let mut bgra = vec![0u8; raw.len()];
    for (src, dst) in raw.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = 255;
    }
    let stride = cairo::Format::ARgb32.stride_for_width(w).ok()?;
    cairo::ImageSurface::create_for_data(bgra, cairo::Format::ARgb32, w as i32, h as i32, stride)
        .ok()
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

fn draw_m3_corners(cr: &cairo::Context, r: Rect, accent: (f64, f64, f64)) {
    let x = r.x as f64;
    let y = r.y as f64;
    let w = r.width as f64;
    let h = r.height as f64;
    let len = 16.0_f64.min(w / 3.0).min(h / 3.0);

    cr.set_source_rgba(accent.0, accent.1, accent.2, 1.0);
    cr.set_line_width(3.5);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);

    cr.move_to(x, y + len);
    cr.line_to(x, y);
    cr.line_to(x + len, y);

    cr.move_to(x + w - len, y);
    cr.line_to(x + w, y);
    cr.line_to(x + w, y + len);

    cr.move_to(x, y + h - len);
    cr.line_to(x, y + h);
    cr.line_to(x + len, y + h);

    cr.move_to(x + w - len, y + h);
    cr.line_to(x + w, y + h);
    cr.line_to(x + w, y + h - len);
    let _ = cr.stroke();
}

fn cleanup_temp(path: &Option<PathBuf>) {
    if let Some(p) = path {
        let _ = std::fs::remove_file(p);
    }
}

fn show_recording_bar(app: &Application, recorder: ScreenRecorder, mode_label: String) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("niri-shift-s recording")
        .decorated(false)
        .build();
    window.add_css_class("recording-bar-window");

    window.init_layer_shell();
    window.set_namespace("niri-shift-s-recording");
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, 16);
    window.set_keyboard_mode(KeyboardMode::None);

    let bar = GtkBox::new(Orientation::Horizontal, 10);
    bar.add_css_class("m3-rec-bar");

    let dot = GtkBox::new(Orientation::Horizontal, 0);
    dot.add_css_class("rec-dot");
    dot.set_valign(Align::Center);
    bar.append(&dot);

    let timer_label = Label::new(Some("00:00"));
    timer_label.add_css_class("rec-timer");
    bar.append(&timer_label);

    let mode_lbl = Label::new(Some(&mode_label));
    mode_lbl.add_css_class("rec-mode-label");
    bar.append(&mode_lbl);

    let stop_btn = Button::with_label("■ Stop");
    stop_btn.add_css_class("m3-stop-btn");
    bar.append(&stop_btn);

    window.set_child(Some(&bar));

    let recorder = Rc::new(RefCell::new(recorder));
    let stopped = Rc::new(RefCell::new(false));
    let start_time = Instant::now();

    let do_stop: Rc<dyn Fn()> = {
        let recorder = recorder.clone();
        let stopped = stopped.clone();
        let window = window.clone();
        let app = app.clone();
        Rc::new(move || {
            if *stopped.borrow() {
                return;
            }
            *stopped.borrow_mut() = true;
            recorder.borrow_mut().stop();
            window.close();
            app.quit();
        })
    };

    {
        let do_stop = do_stop.clone();
        stop_btn.connect_clicked(move |_| do_stop());
    }

    {
        let recorder = recorder.clone();
        let stopped = stopped.clone();
        let do_stop = do_stop.clone();
        let dot = dot.clone();
        glib::timeout_add_local(Duration::from_millis(300), move || {
            if *stopped.borrow() {
                return glib::ControlFlow::Break;
            }
            if !recorder.borrow_mut().is_running() {
                do_stop();
                return glib::ControlFlow::Break;
            }
            let elapsed = start_time.elapsed();
            let secs = elapsed.as_secs();
            timer_label.set_label(&format!("{:02}:{:02}", secs / 60, secs % 60));
            if (elapsed.as_millis() / 600) % 2 == 0 {
                dot.remove_css_class("dim");
            } else {
                dot.add_css_class("dim");
            }
            glib::ControlFlow::Continue
        });
    }

    window.present();
}

pub fn build_overlay(
    app: &Application,
    output_info: OutputInfo,
    frozen_capture: Option<PathBuf>,
) {
    install_css();

    let bg_surface = frozen_capture
        .as_deref()
        .and_then(load_png_as_cairo_surface);

    let state = Rc::new(RefCell::new(OverlayState {
        kind: CaptureKind::Screenshot,
        shape: CaptureShape::Rectangle,
        dragging: false,
        start_x: 0.0,
        start_y: 0.0,
        cur_x: 0.0,
        cur_y: 0.0,
        output_info,
        frozen_capture,
        bg_surface,
        badge_spring: Spring::new(0.0, 0.0, 420.0, 22.0),
        fullscreen_spring: Spring::new(0.0, 0.0, 320.0, 18.0),
        corner_spring: Spring::new(0.0, 0.0, 480.0, 20.0),
        last_draw: Instant::now(),
    }));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("niri-shift-s")
        .decorated(false)
        .build();
    window.add_css_class("overlay-window");

    window.init_layer_shell();
    window.set_namespace("niri-shift-s");
    window.set_layer(Layer::Overlay);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::Exclusive);

    let root = Overlay::new();
    window.set_child(Some(&root));

    let canvas = DrawingArea::new();
    canvas.set_hexpand(true);
    canvas.set_vexpand(true);
    canvas.set_cursor_from_name(Some("crosshair"));
    root.set_child(Some(&canvas));

    // Material 3 Expressive Floating Toolbar
    let toolbar = GtkBox::new(Orientation::Horizontal, 6);
    toolbar.add_css_class("m3-toolbar");
    toolbar.set_halign(Align::Center);
    toolbar.set_valign(Align::Start);
    toolbar.set_margin_top(64);
    toolbar.set_opacity(0.0);

    let group = GtkBox::new(Orientation::Horizontal, 2);
    group.add_css_class("m3-connected-group");

    let btn_screenshot = Button::new();
    let screenshot_box = GtkBox::new(Orientation::Horizontal, 0);
    screenshot_box.set_halign(Align::Center);
    screenshot_box.set_valign(Align::Center);
    let screenshot_icon_slot = GtkBox::new(Orientation::Horizontal, 0);
    screenshot_icon_slot.set_halign(Align::Center);
    screenshot_icon_slot.set_valign(Align::Center);
    let screenshot_revealer = Revealer::new();
    screenshot_revealer.set_transition_type(RevealerTransitionType::SlideRight);
    screenshot_revealer.set_transition_duration(90);
    let screenshot_lbl = Label::new(Some("Screenshot"));
    screenshot_lbl.set_margin_start(6);
    screenshot_revealer.set_child(Some(&screenshot_lbl));
    screenshot_box.append(&screenshot_icon_slot);
    screenshot_box.append(&screenshot_revealer);
    btn_screenshot.set_child(Some(&screenshot_box));
    btn_screenshot.set_tooltip_text(Some("Screenshot (S)"));
    btn_screenshot.add_css_class("m3-seg-btn");
    group.append(&btn_screenshot);

    let btn_record = Button::new();
    let record_box = GtkBox::new(Orientation::Horizontal, 0);
    record_box.set_halign(Align::Center);
    record_box.set_valign(Align::Center);
    let record_icon_slot = GtkBox::new(Orientation::Horizontal, 0);
    record_icon_slot.set_halign(Align::Center);
    record_icon_slot.set_valign(Align::Center);
    let record_revealer = Revealer::new();
    record_revealer.set_transition_type(RevealerTransitionType::SlideLeft);
    record_revealer.set_transition_duration(90);
    let record_lbl = Label::new(Some("Record"));
    record_lbl.set_margin_start(6);
    record_revealer.set_child(Some(&record_lbl));
    record_box.append(&record_icon_slot);
    record_box.append(&record_revealer);
    btn_record.set_child(Some(&record_box));
    btn_record.set_tooltip_text(Some("Screen Recording (R)"));
    btn_record.add_css_class("m3-seg-btn");
    group.append(&btn_record);

    toolbar.append(&group);

    let shape_btn = Button::new();
    shape_btn.add_css_class("m3-shape-btn");
    let shape_btn_box = GtkBox::new(Orientation::Horizontal, 8);
    let shape_stack = Stack::new();
    shape_stack.set_transition_type(StackTransitionType::SlideUpDown);
    shape_stack.set_transition_duration(90);

    let make_shape_chip = |title: &str, svg: &str| -> GtkBox {
        let b = GtkBox::new(Orientation::Horizontal, 7);
        b.set_halign(Align::Center);
        b.set_valign(Align::Center);
        b.append(&svg_image(svg, 17));
        b.append(&Label::new(Some(title)));
        b
    };
    shape_stack.add_named(&make_shape_chip("Rectangle", ICON_RECT_SVG), Some("rect"));
    shape_stack.add_named(&make_shape_chip("Full screen", ICON_FULL_SVG), Some("full"));

    let chevron = svg_image(ICON_CHEVRON_SVG, 15);
    shape_btn_box.append(&shape_stack);
    shape_btn_box.append(&chevron);
    shape_btn.set_child(Some(&shape_btn_box));
    toolbar.append(&shape_btn);

    // Inline M3 Expressive dropdown menu (Revealer on the same overlay -> 0ms open)
    let menu_revealer = Revealer::new();
    menu_revealer.set_transition_type(RevealerTransitionType::SlideDown);
    menu_revealer.set_transition_duration(80);
    menu_revealer.set_reveal_child(false);
    menu_revealer.set_halign(Align::Center);
    menu_revealer.set_valign(Align::Start);
    menu_revealer.set_margin_top(124);
    menu_revealer.set_margin_start(110);

    let pop_box = GtkBox::new(Orientation::Vertical, 4);
    pop_box.add_css_class("m3-menu-card");

    let make_shape_item = |title: &str, svg: &str| -> Button {
        let btn = Button::new();
        btn.add_css_class("m3-menu-item");
        let b = GtkBox::new(Orientation::Horizontal, 10);
        b.append(&svg_image(svg, 17));
        let lbl = Label::new(Some(title));
        lbl.set_xalign(0.0);
        lbl.set_hexpand(true);
        b.append(&lbl);
        btn.set_child(Some(&b));
        btn
    };

    let item_rect = make_shape_item("Rectangle", ICON_RECT_SVG);
    let item_full = make_shape_item("Full screen", ICON_FULL_SVG);
    pop_box.append(&item_rect);
    pop_box.append(&item_full);
    menu_revealer.set_child(Some(&pop_box));

    let divider = GtkBox::new(Orientation::Vertical, 0);
    divider.add_css_class("m3-divider");
    toolbar.append(&divider);

    let close_btn = Button::new();
    let close_icon = svg_image(ICON_CLOSE_SVG, 17);
    close_icon.set_halign(Align::Center);
    close_icon.set_valign(Align::Center);
    close_btn.set_child(Some(&close_icon));
    close_btn.set_size_request(40, 40);
    close_btn.set_tooltip_text(Some("Close (Esc)"));
    close_btn.add_css_class("m3-icon-btn");
    toolbar.append(&close_btn);

    root.add_overlay(&toolbar);
    root.add_overlay(&menu_revealer);

    let hint_label = Label::new(None);
    hint_label.set_visible(false);

    // Lightweight on-demand animation runner (no per-frame layout reflow -> smooth 60fps)
    let opacity_spring = Rc::new(RefCell::new(Spring::new(0.0, 1.0, 1400.0, 55.0)));
    let anim_running = Rc::new(RefCell::new(false));

    let ensure_anim: Rc<dyn Fn()> = {
        let opacity_spring = opacity_spring.clone();
        let anim_running = anim_running.clone();
        let toolbar = toolbar.clone();
        let canvas = canvas.clone();
        let state = state.clone();
        Rc::new(move || {
            if *anim_running.borrow() {
                return;
            }
            *anim_running.borrow_mut() = true;
            let opacity_spring = opacity_spring.clone();
            let anim_running = anim_running.clone();
            let toolbar = toolbar.clone();
            let canvas = canvas.clone();
            let state = state.clone();
            let last_tick = Rc::new(RefCell::new(Instant::now()));

            glib::timeout_add_local(Duration::from_millis(16), move || {
                let now = Instant::now();
                let dt = now.duration_since(*last_tick.borrow()).as_secs_f64();
                *last_tick.borrow_mut() = now;

                let b = opacity_spring.borrow_mut().step(dt);
                if b {
                    let op = opacity_spring.borrow().value.clamp(0.0, 1.0);
                    toolbar.set_opacity(op);
                }

                let mut st = state.borrow_mut();
                let c1 = st.badge_spring.step(dt);
                let c2 = st.fullscreen_spring.step(dt);
                let c3 = st.corner_spring.step(dt);
                drop(st);
                if c1 || c2 || c3 {
                    canvas.queue_draw();
                }

                if b || c1 || c2 || c3 {
                    glib::ControlFlow::Continue
                } else {
                    *anim_running.borrow_mut() = false;
                    glib::ControlFlow::Break
                }
            });
        })
    };
    ensure_anim();

    {
        let menu_revealer = menu_revealer.clone();
        shape_btn.connect_clicked(move |_| {
            menu_revealer.set_reveal_child(!menu_revealer.reveals_child());
        });
    }

    let trigger_bounce: Rc<dyn Fn()> = {
        let ensure_anim = ensure_anim.clone();
        Rc::new(move || {
            ensure_anim();
        })
    };

    let sync_ui: Rc<dyn Fn()> = {
        let state = state.clone();
        let btn_screenshot = btn_screenshot.clone();
        let btn_record = btn_record.clone();
        let screenshot_icon_slot = screenshot_icon_slot.clone();
        let record_icon_slot = record_icon_slot.clone();
        let screenshot_revealer = screenshot_revealer.clone();
        let record_revealer = record_revealer.clone();
        let item_rect = item_rect.clone();
        let item_full = item_full.clone();
        let shape_stack = shape_stack.clone();
        let canvas = canvas.clone();
        let hint_label = hint_label.clone();
        Rc::new(move || {
            let mut st = state.borrow_mut();
            btn_screenshot.remove_css_class("active-screenshot");
            btn_record.remove_css_class("active-record");
            while let Some(c) = screenshot_icon_slot.first_child() {
                screenshot_icon_slot.remove(&c);
            }
            while let Some(c) = record_icon_slot.first_child() {
                record_icon_slot.remove(&c);
            }
            match st.kind {
                CaptureKind::Screenshot => {
                    btn_screenshot.add_css_class("active-screenshot");
                    screenshot_icon_slot.append(&svg_image(ICON_CAMERA_ACTIVE, 18));
                    record_icon_slot.append(&svg_image(ICON_VIDEO_LIGHT, 18));
                    screenshot_revealer.set_reveal_child(true);
                    record_revealer.set_reveal_child(false);
                }
                CaptureKind::Record => {
                    btn_record.add_css_class("active-record");
                    screenshot_icon_slot.append(&svg_image(ICON_CAMERA_LIGHT, 18));
                    record_icon_slot.append(&svg_image(ICON_VIDEO_ACTIVE, 18));
                    screenshot_revealer.set_reveal_child(false);
                    record_revealer.set_reveal_child(true);
                }
            }

            item_rect.remove_css_class("selected");
            item_full.remove_css_class("selected");
            let action = match st.kind {
                CaptureKind::Screenshot => "capture",
                CaptureKind::Record => "record",
            };
            match st.shape {
                CaptureShape::Rectangle => {
                    item_rect.add_css_class("selected");
                    shape_stack.set_visible_child_name("rect");
                    canvas.set_cursor_from_name(Some("crosshair"));
                    st.fullscreen_spring.target = 0.0;
                    hint_label.set_label(&format!(
                        "Drag to select region to {action}  •  S / R switch mode  •  Esc cancel"
                    ));
                }
                CaptureShape::Fullscreen => {
                    item_full.add_css_class("selected");
                    shape_stack.set_visible_child_name("full");
                    canvas.set_cursor_from_name(Some("pointer"));
                    st.fullscreen_spring = Spring::new(0.0, 1.0, 1200.0, 25.0);
                    hint_label.set_label(&format!(
                        "Click anywhere or press Enter to {action} full screen  •  Esc cancel"
                    ));
                }
            }
            drop(st);
            canvas.queue_draw();
        })
    };

    let closing = Rc::new(RefCell::new(false));
    let cancel: Rc<dyn Fn()> = {
        let state = state.clone();
        let window = window.clone();
        let app = app.clone();
        let closing = closing.clone();
        let opacity_spring = opacity_spring.clone();
        let menu_revealer = menu_revealer.clone();
        let ensure_anim = ensure_anim.clone();
        Rc::new(move || {
            if *closing.borrow() {
                return;
            }
            *closing.borrow_mut() = true;
            menu_revealer.set_reveal_child(false);
            {
                let mut os = opacity_spring.borrow_mut();
                os.target = 0.0;
                os.stiffness = 1600.0;
                os.damping = 52.0;
            }
            state.borrow_mut().fullscreen_spring.target = 0.0;
            ensure_anim();

            let state = state.clone();
            let window = window.clone();
            let app = app.clone();
            glib::timeout_add_local_once(Duration::from_millis(100), move || {
                cleanup_temp(&state.borrow().frozen_capture);
                window.close();
                app.quit();
            });
        })
    };

    let execute_capture: Rc<dyn Fn(Option<Rect>)> = {
        let state = state.clone();
        let window = window.clone();
        let canvas = canvas.clone();
        let app = app.clone();
        Rc::new(move |region| {
            let (kind, output_info, frozen_capture) = {
                let st = state.borrow();
                (st.kind, st.output_info.clone(), st.frozen_capture.clone())
            };

            match kind {
                CaptureKind::Screenshot => {
                    let w = if canvas.width() > 0 {
                        canvas.width()
                    } else {
                        output_info.logical_width
                    };
                    let h = if canvas.height() > 0 {
                        canvas.height()
                    } else {
                        output_info.logical_height
                    };
                    window.set_visible(false);
                    // Wait briefly for compositor to unmap overlay before capturing
                    let tmp_path = std::env::temp_dir()
                        .join(format!("niri-shift-s-{}.png", output_info.name));
                    let window_c = window.clone();
                    let app_c = app.clone();
                    glib::timeout_add_local_once(Duration::from_millis(60), move || {
                        match crate::niri::capture_focused_screen(&tmp_path) {
                            Ok(src_path) => {
                                if let Err(err) = save_screenshot(&src_path, region, w, h) {
                                    notify("Screenshot failed", &err, "dialog-error");
                                }
                                let _ = std::fs::remove_file(&src_path);
                            }
                            Err(err) => {
                                notify("Screenshot failed", &err, "dialog-error");
                            }
                        }
                        window_c.close();
                        app_c.quit();
                    });
                }
                CaptureKind::Record => {
                    cleanup_temp(&frozen_capture);
                    let mut recorder = ScreenRecorder::new();
                    if let Err(err) = recorder.start(
                        &output_info.name,
                        output_info.logical_x,
                        output_info.logical_y,
                        region,
                        output_info.scale,
                        60,
                        true,
                    ) {
                        notify("Recording failed", &err, "dialog-error");
                        window.close();
                        app.quit();
                        return;
                    }
                    let mode_label = match region {
                        Some(r) => format!("{}×{}", r.width, r.height),
                        None => output_info.name.clone(),
                    };
                    window.close();
                    show_recording_bar(&app, recorder, mode_label);
                }
            }
        })
    };

    // Toolbar signals
    {
        let state = state.clone();
        let sync_ui = sync_ui.clone();
        let trigger_bounce = trigger_bounce.clone();
        btn_screenshot.connect_clicked(move |_| {
            {
                let mut st = state.borrow_mut();
                st.kind = CaptureKind::Screenshot;
                st.dragging = false;
            }
            trigger_bounce();
            sync_ui();
        });
    }
    {
        let state = state.clone();
        let sync_ui = sync_ui.clone();
        let trigger_bounce = trigger_bounce.clone();
        btn_record.connect_clicked(move |_| {
            {
                let mut st = state.borrow_mut();
                st.kind = CaptureKind::Record;
                st.dragging = false;
            }
            trigger_bounce();
            sync_ui();
        });
    }
    {
        let state = state.clone();
        let sync_ui = sync_ui.clone();
        let trigger_bounce = trigger_bounce.clone();
        let menu_revealer = menu_revealer.clone();
        item_rect.connect_clicked(move |_| {
            menu_revealer.set_reveal_child(false);
            {
                let mut st = state.borrow_mut();
                st.shape = CaptureShape::Rectangle;
                st.dragging = false;
            }
            trigger_bounce();
            sync_ui();
        });
    }
    {
        let state = state.clone();
        let sync_ui = sync_ui.clone();
        let trigger_bounce = trigger_bounce.clone();
        let menu_revealer = menu_revealer.clone();
        item_full.connect_clicked(move |_| {
            menu_revealer.set_reveal_child(false);
            {
                let mut st = state.borrow_mut();
                st.shape = CaptureShape::Fullscreen;
                st.dragging = false;
            }
            trigger_bounce();
            sync_ui();
        });
    }
    {
        let cancel = cancel.clone();
        close_btn.connect_clicked(move |_| cancel());
    }

    // Drawing
    {
        let state = state.clone();
        canvas.set_draw_func(move |_area, cr, width, height| {
            let mut st = state.borrow_mut();
            let w = width as f64;
            let h = height as f64;

            if st.kind == CaptureKind::Screenshot {
                if let Some(surf) = st.bg_surface.as_ref() {
                    let _ = cr.save();
                    if surf.width() != width || surf.height() != height {
                        let sx = w / surf.width().max(1) as f64;
                        let sy = h / surf.height().max(1) as f64;
                        cr.scale(sx, sy);
                    }
                    let _ = cr.set_source_surface(surf, 0.0, 0.0);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            } else {
                cr.set_operator(cairo::Operator::Source);
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
                let _ = cr.paint();
                cr.set_operator(cairo::Operator::Over);
            }

            let accent = match st.kind {
                CaptureKind::Screenshot => (0.816, 0.737, 1.0), // M3 Primary #d0bcff
                CaptureKind::Record => (0.949, 0.722, 0.710),   // M3 Error #f2b8b5
            };

            cr.set_source_rgba(0.078, 0.071, 0.094, 0.48); // M3 Scrim
            if st.shape == CaptureShape::Rectangle && st.dragging {
                let r = Rect::from_points(st.start_x, st.start_y, st.cur_x, st.cur_y);
                cr.set_fill_rule(cairo::FillRule::EvenOdd);
                cr.rectangle(0.0, 0.0, w, h);
                cr.rectangle(r.x as f64, r.y as f64, r.width as f64, r.height as f64);
                let _ = cr.fill();

                cr.set_source_rgba(accent.0, accent.1, accent.2, 0.85);
                cr.set_line_width(2.0);
                cr.rectangle(
                    r.x as f64 + 1.0,
                    r.y as f64 + 1.0,
                    (r.width - 2).max(0) as f64,
                    (r.height - 2).max(0) as f64,
                );
                let _ = cr.stroke();

                // Expressive spring-scaled corners & size badge
                let corner_p = st.corner_spring.value.clamp(0.0, 1.2);
                if corner_p > 0.05 {
                    draw_m3_corners(cr, r, accent);
                }

                let scale = st.badge_spring.value.clamp(0.4, 1.18);

                let label = format!("{} × {}", r.width, r.height);
                cr.select_font_face("sans-serif", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                cr.set_font_size(12.0 * scale);
                if let Ok(ext) = cr.text_extents(&label) {
                    let bw = ext.width() + 20.0;
                    let bh = ext.height() + 12.0;
                    let bx = (r.x as f64).max(10.0).min(w - bw - 10.0);
                    let by = if r.y as f64 > bh + 14.0 {
                        r.y as f64 - bh - 10.0
                    } else {
                        r.y as f64 + 10.0
                    };
                    rounded_rect(cr, bx, by, bw, bh, 12.0);
                    cr.set_source_rgba(0.129, 0.122, 0.149, 0.94); // #211f26
                    let _ = cr.fill_preserve();
                    cr.set_source_rgba(0.286, 0.271, 0.310, 1.0); // #49454f
                    cr.set_line_width(1.0);
                    let _ = cr.stroke();

                    cr.set_source_rgba(accent.0, accent.1, accent.2, 1.0);
                    cr.move_to(bx + 10.0, by + bh - 7.0);
                    let _ = cr.show_text(&label);
                }
            } else {
                st.badge_spring.target = 0.0;
                st.corner_spring.target = 0.0;
                cr.rectangle(0.0, 0.0, w, h);
                let _ = cr.fill();

                let p = st.fullscreen_spring.value.clamp(0.0, 1.15);
                if p > 0.02 {
                    let inset = (1.0 - p.min(1.0)) * 28.0 + 2.0;
                    cr.set_source_rgba(accent.0, accent.1, accent.2, (p * 0.9).clamp(0.0, 0.92));
                    cr.set_line_width(4.0 * p.clamp(0.5, 1.15));
                    cr.rectangle(
                        inset,
                        inset,
                        (w - inset * 2.0).max(0.0),
                        (h - inset * 2.0).max(0.0),
                    );
                    let _ = cr.stroke();
                }
            }
        });
    }

    // Drag gesture
    let drag = GestureDrag::new();
    drag.set_button(gdk::BUTTON_PRIMARY);
    {
        let state = state.clone();
        let canvas = canvas.clone();
        let ensure_anim = ensure_anim.clone();
        drag.connect_drag_begin(move |_, x, y| {
            let mut st = state.borrow_mut();
            if st.shape != CaptureShape::Rectangle {
                return;
            }
            st.dragging = true;
            st.start_x = x;
            st.start_y = y;
            st.cur_x = x;
            st.cur_y = y;
            st.badge_spring = Spring::new(0.4, 1.0, 460.0, 20.0);
            st.corner_spring = Spring::new(0.0, 1.0, 480.0, 20.0);
            drop(st);
            ensure_anim();
            canvas.queue_draw();
        });
    }
    {
        let state = state.clone();
        let canvas = canvas.clone();
        drag.connect_drag_update(move |_, ox, oy| {
            let mut st = state.borrow_mut();
            if !st.dragging {
                return;
            }
            st.cur_x = st.start_x + ox;
            st.cur_y = st.start_y + oy;
            canvas.queue_draw();
        });
    }
    {
        let state = state.clone();
        let canvas = canvas.clone();
        let execute_capture = execute_capture.clone();
        drag.connect_drag_end(move |_, ox, oy| {
            let rect = {
                let mut st = state.borrow_mut();
                if !st.dragging {
                    return;
                }
                st.dragging = false;
                st.cur_x = st.start_x + ox;
                st.cur_y = st.start_y + oy;
                Rect::from_points(st.start_x, st.start_y, st.cur_x, st.cur_y)
            };
            if rect.width >= 8 && rect.height >= 8 {
                execute_capture(Some(rect));
            } else {
                canvas.queue_draw();
            }
        });
    }
    canvas.add_controller(drag);

    // Click gesture for Fullscreen
    let click = GestureClick::new();
    click.set_button(gdk::BUTTON_PRIMARY);
    {
        let state = state.clone();
        let execute_capture = execute_capture.clone();
        click.connect_released(move |_, _, _, _| {
            if state.borrow().shape == CaptureShape::Fullscreen {
                execute_capture(None);
            }
        });
    }
    canvas.add_controller(click);

    // Keyboard shortcuts
    let key_ctrl = EventControllerKey::new();
    {
        let state = state.clone();
        let sync_ui = sync_ui.clone();
        let cancel = cancel.clone();
        let execute_capture = execute_capture.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                cancel();
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::s || key == gdk::Key::S {
                {
                    let mut st = state.borrow_mut();
                    st.kind = CaptureKind::Screenshot;
                    st.dragging = false;
                }
                sync_ui();
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::r || key == gdk::Key::R {
                {
                    let mut st = state.borrow_mut();
                    st.kind = CaptureKind::Record;
                    st.dragging = false;
                }
                sync_ui();
                return glib::Propagation::Stop;
            }
            if matches!(
                key,
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space
            ) && state.borrow().shape == CaptureShape::Fullscreen
            {
                execute_capture(None);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_ctrl);

    sync_ui();
    window.present();
}
