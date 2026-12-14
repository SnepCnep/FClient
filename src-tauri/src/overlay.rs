//! The in-game overlay, as v1 had it: a panel opened with a shortcut (your server, this session, friends online), a
//! friends widget that clicks go through, and notifications over the game. All three are ordinary always-on-top
//! windows that show only while the game's window is in front (looked at a few times a second: which process the
//! foreground window belongs to), so they show over FiveM in borderless or windowed mode. The shortcut is a Windows
//! hotkey (RegisterHotKey), not a keyboard hook. Nothing is drawn in, injected into or read from the game.
//!
//! The windows only exist while the game runs (no WebView2 kept around in the tray otherwise). Once made they're
//! hidden and shown, so the shortcut opens the panel at once.

use crate::state::{Inner, Shared};
use fclient_core::fivem::process;
use fclient_core::overlay::{self as layout, Rect};
use fclient_core::settings::Position;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

pub const PANEL: &str = "overlay-panel";
pub const WIDGET: &str = "overlay-widget";
pub const TOAST: &str = "overlay-toast";
const LABELS: [&str; 3] = [PANEL, WIDGET, TOAST];
const TICK: Duration = Duration::from_millis(400);
/// How long a notification's window may take to load before the notification is dropped.
const TOAST_LOAD: Duration = Duration::from_secs(10);

/// What the overlay is doing (kept with the rest of the app's state).
#[derive(Default)]
pub struct Runtime {
    /// The shortcut registered now; and whether Windows took it (another app can own the same keys).
    hotkey: Option<String>,
    pub hotkey_ok: bool,
    foreground: process::Foreground,
    /// The game's window (or the panel opened over it) is in front.
    pub in_game: bool,
    /// The widget is being dragged into place (clicks don't go through it then).
    moving: bool,
    toast: Option<Toast>,
    toast_until: Option<Instant>,
    /// The toast is a test from the settings: it shows outside the game too.
    toast_test: bool,
    next_toast: u64,
    panel_open: bool,
    /// Goes up every time the panel opens (it refreshes then).
    panel_seq: u64,
    /// The window that was in front before the panel (the game gets focus back).
    previous: isize,
    /// Where the panel was put when it opened (a drag away from there is remembered).
    panel_placed: Option<Position>,
    /// The content size each window reported (logical pixels); a window shows once it has one.
    sizes: HashMap<&'static str, (f64, f64)>,
    /// Which windows should show, and which do.
    want: HashSet<&'static str>,
    shown: HashSet<&'static str>,
}

/// A notification over the game.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Toast {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub seconds: u32,
}

/// What the overlay's windows render besides the snapshot (sent as the "overlay" event).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub in_game: bool,
    pub moving: bool,
    pub toast: Option<Toast>,
    pub panel_seq: u64,
}

impl Runtime {
    fn view(&self) -> View {
        View { in_game: self.in_game, moving: self.moving, toast: self.toast.clone(), panel_seq: self.panel_seq }
    }
}

/// Debug builds can name another program as "the game" (FCLIENT_OVERLAY_TEST_GAME=notepad.exe), to try the overlay
/// without FiveM.
fn test_game() -> Option<&'static str> {
    if !cfg!(debug_assertions) {
        return None;
    }
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| std::env::var("FCLIENT_OVERLAY_TEST_GAME").ok().filter(|n| !n.trim().is_empty())).as_deref()
}

/// The overlay is on and the game runs (with an account or without one).
fn active(inner: &Inner) -> bool {
    inner.local.overlay.enabled && inner.account().is_some() && (inner.fivem.game || test_game().is_some())
}

/// The overlay shows friends right now, so the friend list is worth keeping fresh.
pub fn wants_friends(inner: &Inner) -> bool {
    let o = &inner.local.overlay;
    active(inner) && (o.widget || o.panel_friends)
}

/// The panel is open (friends are polled as if the window showed).
pub fn panel_open(inner: &Inner) -> bool {
    inner.overlay.panel_open
}

pub fn view(inner: &Inner) -> View {
    inner.overlay.view()
}

fn emit_view(app: &AppHandle) {
    let view = view(&app.state::<Shared>().lock());
    let _ = app.emit("overlay", view);
}

/// Registers the shortcut from the settings (again, when it changed) or none while the overlay is off.
pub fn apply(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let shared = app.state::<Shared>();
    let wanted = {
        let inner = shared.lock();
        let o = &inner.local.overlay;
        if o.enabled { layout::hotkey_for_registration(&o.hotkey) } else { None }
    };
    if shared.lock().overlay.hotkey == wanted {
        return;
    }
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let ok = match wanted.as_deref() {
        Some(keys) => match shortcuts.register(keys) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("the overlay shortcut {keys} couldn't be registered: {err}");
                false
            }
        },
        None => false,
    };
    let mut inner = shared.lock();
    inner.overlay.hotkey = wanted;
    inner.overlay.hotkey_ok = ok;
}

/// The shortcut was pressed: opens the panel over the game, or closes it.
pub fn shortcut_pressed(app: &AppHandle) {
    // Windows are made off the main thread (making a WebView2 window inside its own event can hang on Windows).
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let open = {
            let shared = app.state::<Shared>();
            let mut inner = shared.lock();
            if inner.overlay.panel_open {
                false
            } else {
                // Only over the game: on the desktop the shortcut does nothing.
                active(&inner) && inner.overlay.foreground.game_in_front(test_game())
            }
        };
        if open {
            open_panel(&app);
        } else {
            close_panel(&app, true);
        }
    });
}

fn open_panel(app: &AppHandle) {
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        let rt = &mut inner.overlay;
        rt.previous = process::foreground_window();
        rt.panel_open = true;
        rt.in_game = true;
        rt.panel_seq += 1;
        rt.want.insert(PANEL);
        // Fresh friends while it's open.
        inner.scheduler.trigger(fclient_core::protocol::Reason::Open, Instant::now());
    }
    ensure(app, PANEL);
    reconcile(app, PANEL);
    emit_view(app);
}

/// Closes the panel (hides it; it's made again only after the game restarts). `give_back`: focus goes back to the
/// window that had it (the game), as when it's closed with the shortcut or Esc; not when you clicked elsewhere.
pub fn close_panel(app: &AppHandle, give_back: bool) {
    let shared = app.state::<Shared>();
    if !shared.lock().overlay.panel_open {
        return;
    }
    // Asked before taking the lock: a window call waits for the main thread, which may be waiting for the lock.
    let now = app.get_webview_window(PANEL).and_then(|w| w.outer_position().ok()).map(|p| Position { x: p.x, y: p.y });
    let (previous, dragged) = {
        let mut inner = shared.lock();
        if !inner.overlay.panel_open {
            return;
        }
        inner.overlay.panel_open = false;
        inner.overlay.want.remove(PANEL);
        let placed = inner.overlay.panel_placed;
        let dragged = now.filter(|now| placed.is_some_and(|placed| placed != *now));
        if let Some(position) = dragged {
            inner.local.overlay.panel_position = Some(position);
            inner.save_local();
        }
        (inner.overlay.previous, dragged.is_some())
    };
    reconcile(app, PANEL);
    if give_back {
        process::bring_to_front(previous);
    }
    emit_view(app);
    if dragged {
        crate::engine::emit(app);
    }
}

/// The panel lost focus (you clicked back into the game or elsewhere): it closes, like Discord's overlay. Only once
/// it really showed (a window can report losing focus while it's being made).
pub fn panel_blurred(app: &AppHandle) {
    if app.state::<Shared>().lock().overlay.shown.contains(PANEL) {
        close_panel(app, false);
    }
}

/// A window was closed (the game stopped, or the overlay was turned off): it's made again when needed.
pub fn destroyed(app: &AppHandle, label: &str) {
    let shared = app.state::<Shared>();
    let mut inner = shared.lock();
    let rt = &mut inner.overlay;
    if let Some(label) = LABELS.into_iter().find(|l| *l == label) {
        rt.sizes.remove(label);
        rt.shown.remove(label);
    }
}

/// A notification: over the game when that's on and the game is in front, otherwise Windows' own.
pub fn notify(app: &AppHandle, title: String, body: String) {
    let over_game = {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        let wanted = active(&inner) && inner.local.overlay.toasts && inner.overlay.in_game;
        if wanted {
            show_toast(&mut inner, title.clone(), body.clone(), false);
        }
        wanted
    };
    if over_game {
        ensure(app, TOAST);
        reconcile(app, TOAST);
        emit_view(app);
    } else {
        let _ = app.notification().builder().title(title).body(body).show();
    }
}

fn show_toast(inner: &mut Inner, title: String, body: String, test: bool) {
    let seconds = inner.local.overlay.toast_seconds.clamp(2, 30);
    let rt = &mut inner.overlay;
    rt.next_toast += 1;
    rt.toast = Some(Toast { id: rt.next_toast, title, body, seconds });
    rt.toast_test = test;
    rt.want.insert(TOAST);
    // Its time runs while it's on screen: from now when one already shows (only the text changes), otherwise from when
    // its window has rendered it (see `reconcile`); until then this only drops one whose window never got that far.
    let shown = rt.shown.contains(TOAST);
    let wait = if shown { Duration::ZERO } else { TOAST_LOAD };
    rt.toast_until = Some(Instant::now() + Duration::from_secs(seconds.into()) + wait);
    // It shows once the window has rendered this one and says its size (not with the last one's text).
    if !shown {
        rt.sizes.remove(TOAST);
    }
}

/// A test notification from the settings (it shows outside the game too, to see the corner and size).
pub fn test_toast(app: &AppHandle, title: String, body: String) {
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        if !inner.local.overlay.enabled {
            return;
        }
        show_toast(&mut inner, title, body, true);
    }
    ensure(app, TOAST);
    reconcile(app, TOAST);
    emit_view(app);
}

pub fn dismiss_toast(app: &AppHandle) {
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        inner.overlay.toast = None;
        inner.overlay.toast_until = None;
        inner.overlay.want.remove(TOAST);
    }
    reconcile(app, TOAST);
    emit_view(app);
}

/// Shows the widget so it can be dragged (also outside the game); `move_done` saves where it is.
pub fn move_widget(app: &AppHandle) {
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        if !inner.local.overlay.enabled {
            return;
        }
        inner.overlay.moving = true;
        inner.overlay.want.insert(WIDGET);
    }
    if let Some(window) = ensure(app, WIDGET) {
        layout::set_click_through(hwnd(&window), false);
    }
    reconcile(app, WIDGET);
    emit_view(app);
}

pub fn move_done(app: &AppHandle) {
    let window = app.get_webview_window(WIDGET);
    // Asked before taking the lock (a window call waits for the main thread).
    let position = window.as_ref().and_then(|w| w.outer_position().ok());
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        if !inner.overlay.moving {
            return;
        }
        inner.overlay.moving = false;
        if let Some(p) = position {
            inner.local.overlay.widget_position = Some(Position { x: p.x, y: p.y });
            inner.save_local();
        }
    }
    if let Some(window) = window {
        layout::set_click_through(hwnd(&window), true);
    }
    tick(app);
    emit_view(app);
    crate::engine::emit(app);
}

/// Back to the default places (panel top right, widget top left).
pub fn reset_positions(app: &AppHandle) {
    {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        inner.local.overlay.panel_position = None;
        inner.local.overlay.widget_position = None;
        inner.save_local();
    }
    for label in [PANEL, WIDGET] {
        if let Some(window) = app.get_webview_window(label) {
            place(app, &window, label);
        }
    }
    crate::engine::emit(app);
}

/// A window says how big its content is (logical pixels): it gets that size, and shows if it should.
pub fn fit(app: &AppHandle, label: &str, width: f64, height: f64) {
    let Some(label) = LABELS.into_iter().find(|l| *l == label) else { return };
    let Some(window) = app.get_webview_window(label) else { return };
    let size = (width.clamp(40.0, 900.0).ceil(), height.clamp(20.0, 1200.0).ceil());
    let first = {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        inner.overlay.sizes.insert(label, size).is_none()
    };
    let _ = window.set_size(LogicalSize::new(size.0, size.1));
    // Notifications sit in a corner (a bottom one moves up as it grows); the panel and widget keep their place.
    if label == TOAST || first {
        place(app, &window, label);
    }
    reconcile(app, label);
}

/// Makes the window if it doesn't exist yet (hidden until it has its size).
fn ensure(app: &AppHandle, label: &'static str) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window(label) {
        return Some(window);
    }
    let panel = label == PANEL;
    let kind = label.trim_start_matches("overlay-");
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html#overlay={kind}").into()))
        .title("FClient overlay")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        // Only the panel takes focus (when it shows, to click in it); the widget and notifications never take it from
        // the game.
        .focused(false)
        .focusable(panel)
        .inner_size(320.0, 80.0)
        .build();
    match built {
        Ok(window) => {
            if label == WIDGET {
                let moving = app.state::<Shared>().lock().overlay.moving;
                // Not with the window library's own setting: see `layout::set_click_through`.
                layout::set_click_through(hwnd(&window), !moving);
            }
            Some(window)
        }
        Err(err) => {
            log::error!("could not open the overlay's {kind}: {err}");
            None
        }
    }
}

/// Shows or hides a window as wanted (once it has its size), placing it when it shows.
fn reconcile(app: &AppHandle, label: &'static str) {
    let Some(window) = app.get_webview_window(label) else { return };
    let handle = hwnd(&window);
    let (want, recorded, sized) = {
        let shared = app.state::<Shared>();
        let inner = shared.lock();
        let rt = &inner.overlay;
        (rt.want.contains(label), rt.shown.contains(label), rt.sizes.contains_key(label))
    };
    // The widget and notifications are shown and hidden here, not by the window library, so Windows is asked whether
    // they really are on screen: one that got hidden some other way shows again at the next look. The panel is the
    // library's own.
    let shown = if label == PANEL { recorded } else { layout::is_visible(handle) };
    if want && sized && !shown {
        if label != TOAST {
            place(app, &window, label);
        }
        if label == PANEL {
            let _ = window.show();
            let _ = window.set_focus();
        } else {
            layout::show_without_focus(handle, true);
        }
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        let rt = &mut inner.overlay;
        rt.shown.insert(label);
        if label == TOAST {
            // Its time starts now that it's on screen, not while its window was still loading.
            if let Some(seconds) = rt.toast.as_ref().map(|t| t.seconds) {
                rt.toast_until = Some(Instant::now() + Duration::from_secs(seconds.into()));
            }
        }
    } else if !want && shown {
        if label == PANEL {
            let _ = window.hide();
        } else {
            layout::show_without_focus(handle, false);
        }
        app.state::<Shared>().lock().overlay.shown.remove(label);
    } else if shown != recorded {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        if shown {
            inner.overlay.shown.insert(label);
        } else {
            inner.overlay.shown.remove(label);
        }
    }
}

fn hwnd(window: &WebviewWindow) -> isize {
    #[cfg(windows)]
    return window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    {
        let _ = window;
        0
    }
}

/// Puts a window where it belongs on the screen: where it was dragged to, or its default corner.
fn place(app: &AppHandle, window: &WebviewWindow, label: &str) {
    let Ok(Some(monitor)) = app.primary_monitor() else { return };
    let screens: Vec<Rect> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| Rect { x: m.position().x, y: m.position().y, width: m.size().width as i32, height: m.size().height as i32 })
        .collect();
    let area = monitor.work_area();
    let area = Rect { x: area.position.x, y: area.position.y, width: area.size.width as i32, height: area.size.height as i32 };
    let scale = monitor.scale_factor();
    let (saved, corner, margin, size) = {
        let shared = app.state::<Shared>();
        let inner = shared.lock();
        let o = &inner.local.overlay;
        let size = inner.overlay.sizes.get(label).copied().unwrap_or((320.0, 80.0));
        match label {
            PANEL => (o.panel_position, "top-right".to_string(), 8.0, size),
            WIDGET => (o.widget_position, "top-left".to_string(), 12.0, size),
            _ => (None, o.toast_corner.clone(), 8.0, size),
        }
    };
    let physical = ((size.0 * scale).round() as i32, (size.1 * scale).round() as i32);
    let at = layout::place(saved, physical, &corner, area, &screens, (margin * scale).round() as i32);
    let _ = window.set_position(PhysicalPosition::new(at.x, at.y));
    if label == PANEL {
        app.state::<Shared>().lock().overlay.panel_placed = Some(at);
    }
}

/// Runs the overlay: a look at which window is in front a few times a second while the game runs, and the windows
/// shown, hidden, made or closed to match.
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            tick(&app);
        }
    });
}

fn tick(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let (keep, view_changed) = {
        let mut inner = shared.lock();
        let active = active(&inner);
        let o = inner.local.overlay.clone();
        let signed_in = inner.account().is_some();
        let rt = &mut inner.overlay;
        let in_game = active && (rt.panel_open || rt.foreground.game_in_front(test_game()));
        let before = (rt.in_game, rt.toast.as_ref().map(|t| t.id));

        // Notifications go when their time is up, and when you switch away from the game (a test one stays).
        if rt.toast_until.is_some_and(|until| until <= Instant::now()) || (rt.toast.is_some() && !in_game && !rt.toast_test) {
            rt.toast = None;
            rt.toast_until = None;
        }
        if !o.enabled || !signed_in {
            rt.moving = false;
        }
        rt.in_game = in_game;

        let widget = rt.moving || (active && o.widget && (in_game || !o.widget_only_in_game));
        for (label, show) in [(WIDGET, widget), (TOAST, rt.toast.is_some()), (PANEL, rt.panel_open && active)] {
            if show {
                rt.want.insert(label);
            } else {
                rt.want.remove(label);
            }
        }
        if !active {
            rt.panel_open = false;
        }
        // Windows stay (hidden) while the game runs; otherwise they're closed, so nothing is kept in the tray.
        let keep = [
            (WIDGET, rt.moving || (active && o.widget)),
            (TOAST, rt.toast.is_some() || active),
            (PANEL, active),
        ];
        let after = (rt.in_game, rt.toast.as_ref().map(|t| t.id));
        (keep, before != after)
    };
    for (label, keep) in keep {
        if keep {
            if shared.lock().overlay.want.contains(label) {
                ensure(app, label);
            }
            reconcile(app, label);
        } else if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
    }
    if view_changed {
        emit_view(app);
    }
}
