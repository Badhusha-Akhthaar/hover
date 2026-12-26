//! The popup: what it shows, where it goes, and when it closes.

use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::ai::{AiError, Definition};
use crate::dictionary::Entry;

pub const LABEL: &str = "popup";
const WIDTH: f64 = 360.0;
const MIN_HEIGHT: f64 = 64.0;
const MAX_HEIGHT: f64 = 420.0;
/// Space between the cursor and the popup.
const GAP: f64 = 14.0;

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum View {
    Loading {
        term: String,
        text: &'static str,
    },
    Dictionary {
        entry: Entry,
        ask_ai: bool,
    },
    Ai {
        term: String,
        definition: Definition,
        model: &'static str,
    },
    Message {
        text: String,
        ask_ai: bool,
        settings_button: bool,
    },
}

impl View {
    pub fn message(text: impl Into<String>) -> Self {
        Self::Message {
            text: text.into(),
            ask_ai: false,
            settings_button: false,
        }
    }

    pub fn asking_ai(term: &str) -> Self {
        Self::Loading {
            term: term.into(),
            text: "Asking AI…",
        }
    }
}

impl From<AiError> for View {
    fn from(error: AiError) -> Self {
        Self::Message {
            text: error.message().into(),
            ask_ai: false,
            settings_button: error.fixed_in_settings(),
        }
    }
}

/// What the page asks for: the view, and a note about the clipboard.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    view: View,
    clipboard_lost: bool,
}

#[derive(Default)]
pub struct Popup(Mutex<State>);

#[derive(Default)]
struct State {
    view: Option<View>,
    /// The term being looked up, for the Ask AI button.
    term: Option<String>,
    clipboard_lost: bool,
    height: f64,
    cursor: PhysicalPosition<f64>,
    /// Goes up whenever the popup shows something new or closes, so a late answer is recognised.
    generation: u64,
    request: Option<JoinHandle<()>>,
}

impl Popup {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn shown(&self) -> Option<Shown> {
        let state = self.state();
        Some(Shown {
            view: state.view.clone()?,
            clipboard_lost: state.clipboard_lost,
        })
    }

    /// The Wiktionary page of the entry on show.
    pub fn source_link(&self) -> Option<String> {
        match &self.state().view {
            Some(View::Dictionary { entry, .. }) => Some(entry.link.clone()),
            _ => None,
        }
    }
}

impl State {
    /// Starts over with `view`, and cancels a request that is still running.
    fn replace(&mut self, view: Option<View>) -> u64 {
        if let Some(request) = self.request.take() {
            request.abort();
        }
        self.view = view;
        self.generation += 1;
        self.generation
    }
}

/// Creates the window, hidden. It is reused, so that it opens without a delay.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("popup.html".into()))
        .title("Hover")
        .inner_size(WIDTH, MIN_HEIGHT)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
        .build()?;
    let app = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => close(&app),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(&app);
        }
        _ => {}
    });
    Ok(())
}

/// Opens the popup at `cursor` with a message.
pub fn open_message(app: &AppHandle, cursor: PhysicalPosition<f64>, text: &str) {
    open(app, cursor, View::message(text), None, false);
}

/// Opens the popup at `cursor` for `term`. Returns the number to pass to [`update`].
pub fn open_term(
    app: &AppHandle,
    cursor: PhysicalPosition<f64>,
    term: &str,
    clipboard_lost: bool,
) -> u64 {
    let view = View::Loading {
        term: term.into(),
        text: "Looking it up…",
    };
    open(app, cursor, view, Some(term.into()), clipboard_lost)
}

fn open(
    app: &AppHandle,
    cursor: PhysicalPosition<f64>,
    view: View,
    term: Option<String>,
    clipboard_lost: bool,
) -> u64 {
    let generation = {
        let popup = app.state::<Popup>();
        let mut state = popup.state();
        state.cursor = cursor;
        state.height = MIN_HEIGHT;
        state.term = term;
        state.clipboard_lost = clipboard_lost;
        state.replace(Some(view))
    };
    let _ = app.emit_to(LABEL, "popup-changed", ());
    if let Some(window) = app.get_webview_window(LABEL) {
        fit(app, &window);
        let _ = window.show();
        let _ = window.set_focus();
    }
    generation
}

/// Starts an AI lookup of the term on show, for the Ask AI button. Returns the term and the number
/// to pass to [`update`], or `None` if the popup has no term.
pub fn start_ai(app: &AppHandle) -> Option<(u64, String)> {
    let started = {
        let popup = app.state::<Popup>();
        let mut state = popup.state();
        let term = state.term.clone()?;
        (state.replace(Some(View::asking_ai(&term))), term)
    };
    let _ = app.emit_to(LABEL, "popup-changed", ());
    Some(started)
}

/// Remembers the running request, so that closing the popup cancels it.
pub fn attach(app: &AppHandle, generation: u64, request: JoinHandle<()>) {
    let popup = app.state::<Popup>();
    let mut state = popup.state();
    if state.generation == generation {
        state.request = Some(request);
    } else {
        request.abort();
    }
}

/// Shows a new view, unless the popup has closed or moved on since `generation`.
pub fn update(app: &AppHandle, generation: u64, view: View) {
    {
        let popup = app.state::<Popup>();
        let mut state = popup.state();
        if state.generation != generation {
            return;
        }
        state.view = Some(view);
    }
    let _ = app.emit_to(LABEL, "popup-changed", ());
}

pub fn close(app: &AppHandle) {
    {
        let popup = app.state::<Popup>();
        let mut state = popup.state();
        state.replace(None);
        state.term = None;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Sets the height that the page needs for its content.
pub fn resize(app: &AppHandle, height: f64) {
    if !height.is_finite() {
        return;
    }
    app.state::<Popup>().state().height = height.clamp(MIN_HEIGHT, MAX_HEIGHT);
    if let Some(window) = app.get_webview_window(LABEL) {
        fit(app, &window);
    }
}

fn fit(app: &AppHandle, window: &WebviewWindow) {
    let (cursor, height) = {
        let popup = app.state::<Popup>();
        let state = popup.state();
        (state.cursor, state.height)
    };
    let Some(monitor) = monitor_at(app, cursor) else {
        return;
    };
    let scale = monitor.scale_factor();
    let size = PhysicalSize::new(
        (WIDTH * scale).round() as i32,
        (height * scale).round() as i32,
    );
    let area = monitor.work_area();
    let area = Area {
        left: area.position.x,
        top: area.position.y,
        right: area.position.x + area.size.width as i32,
        bottom: area.position.y + area.size.height as i32,
    };
    let position = place(cursor.cast(), size, area, (GAP * scale).round() as i32);
    // Move first: arriving on a monitor with another scale resizes the window.
    let _ = window.set_position(position);
    let _ = window.set_size(size.cast::<u32>());
}

fn monitor_at(app: &AppHandle, point: PhysicalPosition<f64>) -> Option<Monitor> {
    let monitors = app.available_monitors().ok()?;
    let contains = |monitor: &Monitor| {
        let (position, size) = (monitor.position(), monitor.size());
        let (x, y) = (
            point.x - f64::from(position.x),
            point.y - f64::from(position.y),
        );
        x >= 0.0 && y >= 0.0 && x < f64::from(size.width) && y < f64::from(size.height)
    };
    let index = monitors.iter().position(contains).unwrap_or(0);
    monitors.into_iter().nth(index)
}

#[derive(Clone, Copy)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// Puts the popup below and to the right of the cursor, or on the other side where it doesn't
/// fit, and always inside `area`.
fn place(
    cursor: PhysicalPosition<i32>,
    size: PhysicalSize<i32>,
    area: Area,
    gap: i32,
) -> PhysicalPosition<i32> {
    let axis = |cursor: i32, size: i32, start: i32, end: i32| {
        let after = cursor + gap;
        let position = if after + size <= end {
            after
        } else {
            cursor - gap - size
        };
        // `max` comes last, so that the start of a popup that is too large stays visible.
        position.min(end - size).max(start)
    };
    PhysicalPosition::new(
        axis(cursor.x, size.width, area.left, area.right),
        axis(cursor.y, size.height, area.top, area.bottom),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: PhysicalSize<i32> = PhysicalSize {
        width: 360,
        height: 200,
    };
    const MAIN: Area = Area {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    fn at(x: i32, y: i32, area: Area) -> (i32, i32) {
        let position = place(PhysicalPosition::new(x, y), SIZE, area, 14);
        (position.x, position.y)
    }

    #[test]
    fn opens_beside_the_cursor() {
        assert_eq!(at(100, 100, MAIN), (114, 114));
    }

    #[test]
    fn flips_at_the_right_and_bottom_edges() {
        assert_eq!(at(1900, 100, MAIN), (1900 - 14 - 360, 114));
        assert_eq!(at(100, 1000, MAIN), (114, 1000 - 14 - 200));
    }

    #[test]
    fn stays_inside_every_monitor() {
        // One to the left of and above the main one, so with negative coordinates.
        let left = Area {
            left: -2560,
            top: -300,
            right: 0,
            bottom: 1140,
        };
        // One that is smaller than the popup.
        let tiny = Area {
            left: 0,
            top: 0,
            right: 300,
            bottom: 150,
        };
        for area in [MAIN, left] {
            for x in (area.left..area.right).step_by(37) {
                for y in (area.top..area.bottom + 40).step_by(37) {
                    let (px, py) = at(x, y, area);
                    assert!(px >= area.left && px + SIZE.width <= area.right, "{x},{y}");
                    assert!(py >= area.top && py + SIZE.height <= area.bottom, "{x},{y}");
                }
            }
        }
        assert_eq!(at(10, 10, tiny), (0, 0));
    }

    #[test]
    fn a_new_view_makes_the_old_answer_stale() {
        let mut state = State::default();
        let first = state.replace(Some(View::message("one")));
        let second = state.replace(Some(View::message("two")));
        assert_ne!(first, second);
        assert_ne!(state.replace(None), second);
        assert!(state.view.is_none());
    }
}
