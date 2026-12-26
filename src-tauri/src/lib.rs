//! Hover: select a word, press a shortcut, and see its meaning.

mod lookup;
mod platform;
mod popup;
mod secrets;
mod settings;
mod shortcut;
mod term;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::ShortcutState;

use lookup::LookupError;
use popup::{Popup, View};
use settings::Settings;

struct Hover {
    settings: Mutex<Settings>,
    settings_file: PathBuf,
    /// Why the shortcut doesn't work, if it doesn't.
    shortcut_problem: Mutex<Option<String>>,
    /// Whether a selection is being read, so that two reads never share the clipboard.
    reading: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn run() {
    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| {
            if event.state() == ShortcutState::Pressed {
                look_up_selection(app);
            }
        })
        .build();
    tauri::Builder::default()
        // First, so that a second copy of Hover ends before it does anything else.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_settings(app);
        }))
        .plugin(shortcuts)
        .invoke_handler(tauri::generate_handler![
            popup_view,
            popup_resize,
            popup_close,
            open_settings,
            get_settings,
            save_api_key,
            remove_api_key,
            set_model,
            set_shortcut,
        ])
        .setup(|app| {
            start(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Hover could not start")
        .run(|_, event| {
            // Closing the last window leaves Hover in the tray. Quit passes a code.
            if let RunEvent::ExitRequested {
                api, code: None, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}

fn start(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory)?;

    let settings_file = app.path().app_config_dir()?.join("settings.json");
    let settings = Settings::load(&settings_file);
    let problem = shortcut::parse(&settings.shortcut)
        .and_then(|shortcut| shortcut::register(app, shortcut))
        .err();
    let needs_attention = problem.is_some() || !matches!(secrets::load(), Ok(Some(_)));
    app.manage(Popup::default());
    app.manage(Hover {
        settings: Mutex::new(settings),
        settings_file,
        shortcut_problem: Mutex::new(problem),
        reading: AtomicBool::new(false),
    });

    add_tray_icon(app)?;
    popup::create(app)?;
    if needs_attention {
        show_settings(app);
    }
    Ok(())
}

fn add_tray_icon(app: &AppHandle) -> tauri::Result<()> {
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Hover", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("hover")
        .tooltip("Hover")
        .menu(&Menu::with_items(app, &[&settings, &quit])?)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "settings" => show_settings(app),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Opens the settings window, or brings it to the front.
fn show_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Hover settings")
        .inner_size(460.0, 420.0)
        .resizable(false)
        .maximizable(false)
        .center()
        .build();
}

/// Runs on every press of the shortcut.
fn look_up_selection(app: &AppHandle) {
    let hover = app.state::<Hover>();
    if hover.reading.swap(true, Ordering::SeqCst) {
        return;
    }
    let cursor = app.cursor_position().unwrap_or_default();
    let app = app.clone();
    // Reading waits for keys and for the app in front, so it can't run on the main thread.
    std::thread::spawn(move || {
        let captured = platform::capture_selection();
        app.state::<Hover>().reading.store(false, Ordering::SeqCst);
        match captured {
            Err(error) => {
                popup::open(&app, cursor, View::message(error.message()));
            }
            Ok(captured) => match term::parse(&captured.text) {
                Err(error) => {
                    popup::open(&app, cursor, View::message(error.message()));
                }
                Ok(term) => ask_claude(&app, cursor, term, !captured.clipboard_restored),
            },
        }
    });
}

fn ask_claude(
    app: &AppHandle,
    cursor: tauri::PhysicalPosition<f64>,
    term: String,
    clipboard_lost: bool,
) {
    let key = match secrets::load() {
        Ok(Some(key)) => key,
        Ok(None) => {
            popup::open(app, cursor, LookupError::NoKey.into());
            return;
        }
        Err(message) => {
            popup::open(app, cursor, View::message(message));
            return;
        }
    };
    let model = lock(&app.state::<Hover>().settings).model.clone();
    let generation = popup::open(app, cursor, View::Loading { term: term.clone() });
    let request = tauri::async_runtime::spawn({
        let app = app.clone();
        async move {
            let view = match lookup::define(&key, &model, &term).await {
                Ok(definition) => View::Meaning {
                    term,
                    definition,
                    clipboard_lost,
                },
                Err(error) => error.into(),
            };
            popup::update(&app, generation, view);
        }
    });
    popup::attach(app, generation, request);
}

// Commands for the popup.

#[tauri::command]
fn popup_view(popup: State<'_, Popup>) -> Option<View> {
    popup.view()
}

#[tauri::command]
fn popup_resize(app: AppHandle, height: f64) {
    popup::resize(&app, height);
}

#[tauri::command]
fn popup_close(app: AppHandle) {
    popup::close(&app);
}

/// Async, because creating a window in a blocking command would freeze on Windows.
#[tauri::command]
async fn open_settings(app: AppHandle) {
    popup::close(&app);
    show_settings(&app);
}

// Commands for the settings window. The key goes in, and never comes back out.

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsView {
    has_key: bool,
    key_problem: Option<&'static str>,
    model: String,
    models: [(&'static str, &'static str); 3],
    shortcut: String,
    shortcut_problem: Option<String>,
}

#[tauri::command]
fn get_settings(hover: State<'_, Hover>) -> SettingsView {
    let key = secrets::load();
    let settings = lock(&hover.settings).clone();
    SettingsView {
        has_key: matches!(key, Ok(Some(_))),
        key_problem: key.err(),
        model: settings.model,
        models: lookup::MODELS,
        shortcut: settings.shortcut,
        shortcut_problem: lock(&hover.shortcut_problem).clone(),
    }
}

#[tauri::command]
fn save_api_key(key: String) -> Result<(), &'static str> {
    secrets::save(&key)
}

#[tauri::command]
fn remove_api_key() -> Result<(), &'static str> {
    secrets::remove()
}

fn save_settings(hover: &Hover, new: Settings) -> Result<(), String> {
    new.save(&hover.settings_file)
        .map_err(|error| format!("Hover couldn't save its settings: {error}"))?;
    *lock(&hover.settings) = new;
    Ok(())
}

#[tauri::command]
fn set_model(hover: State<'_, Hover>, model: String) -> Result<(), String> {
    if !settings::is_known_model(&model) {
        return Err("Hover doesn't know that model.".into());
    }
    let new = Settings {
        model,
        ..lock(&hover.settings).clone()
    };
    save_settings(&hover, new)
}

/// Returns the shortcut's name, as it is shown and stored. Async, because the plugin registers
/// shortcuts on the main thread and waits for it.
#[tauri::command]
async fn set_shortcut(
    app: AppHandle,
    hover: State<'_, Hover>,
    shortcut: String,
) -> Result<String, String> {
    let new = shortcut::parse(&shortcut)?;
    let current = lock(&hover.settings).clone();
    shortcut::replace(&app, shortcut::parse(&current.shortcut).ok(), new)?;
    *lock(&hover.shortcut_problem) = None;
    let name = shortcut::name(&new);
    let changed = Settings {
        shortcut: name.clone(),
        ..current
    };
    save_settings(&hover, changed)?;
    Ok(name)
}
