//! Hover: select a word, press a shortcut, and see its meaning.

mod ai;
mod dictionary;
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

use ai::AiError;
use dictionary::DictionaryError;
use popup::{Popup, Shown, View};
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
            ask_ai,
            open_source,
            open_settings,
            get_settings,
            save_api_key,
            remove_api_key,
            set_use_ai,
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
    let shortcut_failed = problem.is_some();
    app.manage(Popup::default());
    app.manage(Hover {
        settings: Mutex::new(settings),
        settings_file,
        shortcut_problem: Mutex::new(problem),
        reading: AtomicBool::new(false),
    });

    add_tray_icon(app)?;
    popup::create(app)?;
    // Lookups need no setup, so Settings opens only if the shortcut can't work.
    if shortcut_failed {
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
        .inner_size(460.0, 640.0)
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
            Err(error) => popup::open_message(&app, cursor, error.message()),
            Ok(captured) => match term::parse(&captured.text) {
                Err(error) => popup::open_message(&app, cursor, &error.message()),
                Ok(term) => {
                    let lost = !captured.clipboard_restored;
                    let generation = popup::open_term(&app, cursor, &term, lost);
                    let request =
                        tauri::async_runtime::spawn(look_up(app.clone(), generation, term));
                    popup::attach(&app, generation, request);
                }
            },
        }
    });
}

fn ai_is_on(app: &AppHandle) -> bool {
    let use_ai = lock(&app.state::<Hover>().settings).use_ai;
    ai_allowed(use_ai, || matches!(secrets::load(), Ok(Some(_))))
}

/// AI may be used only if the user has turned it on and saved a key. With AI off, the credential
/// store isn't even asked.
fn ai_allowed(use_ai: bool, has_key: impl FnOnce() -> bool) -> bool {
    use_ai && has_key()
}

/// What follows the dictionary's answer.
#[derive(Debug)]
enum Next {
    Show(View),
    AskAi,
}

async fn look_up(app: AppHandle, generation: u64, term: String) {
    let result = dictionary::look_up(&term).await;
    match after_dictionary(result, &term, ai_is_on(&app)) {
        Next::Show(view) => popup::update(&app, generation, view),
        Next::AskAi => {
            popup::update(&app, generation, View::asking_ai(&term));
            define_with_ai(app, generation, term).await;
        }
    }
}

/// AI follows by itself only if it is on and the dictionary has no entry. If the dictionary can't
/// answer, the popup offers AI instead. With AI off, nothing leads to it.
fn after_dictionary(
    result: Result<dictionary::Entry, DictionaryError>,
    term: &str,
    ai_is_on: bool,
) -> Next {
    Next::Show(match result {
        Ok(entry) => View::Dictionary {
            entry,
            ask_ai: ai_is_on,
        },
        Err(DictionaryError::NoEntry) if ai_is_on => return Next::AskAi,
        Err(error) => View::Message {
            text: error.message(term),
            ask_ai: ai_is_on,
            settings_button: false,
        },
    })
}

async fn define_with_ai(app: AppHandle, generation: u64, term: String) {
    let view = match ai_view(&app, &term).await {
        Ok(view) => view,
        Err(error) => error.into(),
    };
    popup::update(&app, generation, view);
}

async fn ai_view(app: &AppHandle, term: &str) -> Result<View, AiError> {
    let key = match secrets::load() {
        Ok(Some(key)) => key,
        Ok(None) => return Err(AiError::NoKey),
        Err(message) => return Ok(View::message(message)),
    };
    let id = lock(&app.state::<Hover>().settings).model.clone();
    let model = ai::model(&id).unwrap_or(ai::MODELS[0]);
    Ok(View::Ai {
        term: term.into(),
        definition: ai::define(&key, model, term).await?,
        model: model.name,
    })
}

// Commands for the popup.

#[tauri::command]
fn popup_view(popup: State<'_, Popup>) -> Option<Shown> {
    popup.shown()
}

#[tauri::command]
fn popup_resize(app: AppHandle, height: f64) {
    popup::resize(&app, height);
}

#[tauri::command]
fn popup_close(app: AppHandle) {
    popup::close(&app);
}

#[tauri::command]
fn ask_ai(app: AppHandle) {
    if !ai_is_on(&app) {
        return;
    }
    if let Some((generation, term)) = popup::start_ai(&app) {
        let request = tauri::async_runtime::spawn(define_with_ai(app.clone(), generation, term));
        popup::attach(&app, generation, request);
    }
}

/// Opens the Wiktionary page of the entry on show in the default browser. The page can't choose
/// the link, and `dictionary` has checked where it goes.
#[tauri::command]
fn open_source(app: AppHandle, popup: State<'_, Popup>) {
    if let Some(link) = popup.source_link() {
        let _ = tauri_plugin_opener::open_url(link, None::<&str>);
        popup::close(&app);
    }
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
    use_ai: bool,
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
        use_ai: settings.use_ai,
        has_key: matches!(key, Ok(Some(_))),
        key_problem: key.err(),
        model: settings.model,
        models: ai::MODELS.map(|model| (model.id, model.name)),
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
fn set_use_ai(hover: State<'_, Hover>, use_ai: bool) -> Result<(), String> {
    let new = Settings {
        use_ai,
        ..lock(&hover.settings).clone()
    };
    save_settings(&hover, new)
}

#[tauri::command]
fn set_model(hover: State<'_, Hover>, model: String) -> Result<(), String> {
    if ai::model(&model).is_none() {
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

#[cfg(test)]
mod tests {
    use super::*;

    const FOUND: &str = include_str!("../tests/data/trivial.json");
    const MISSING: &str = include_str!("../tests/data/missing.json");
    const FAILURES: [DictionaryError; 4] = [
        DictionaryError::Offline,
        DictionaryError::RateLimit,
        DictionaryError::Timeout,
        DictionaryError::Unavailable,
    ];

    /// Checks that no answer leads to AI, by itself or with a button.
    fn assert_dictionary_only(ai: bool) {
        let found = after_dictionary(dictionary::recorded(FOUND, "trivial"), "trivial", ai);
        assert!(matches!(
            found,
            Next::Show(View::Dictionary { ask_ai: false, .. })
        ));
        let missing = after_dictionary(dictionary::recorded(MISSING, "zzqxv"), "zzqxv", ai);
        let Next::Show(View::Message {
            text,
            ask_ai,
            settings_button,
        }) = missing
        else {
            panic!("{missing:?}");
        };
        assert_eq!(text, "No entry found for “zzqxv”.");
        assert!(!ask_ai && !settings_button);
        for failure in FAILURES {
            let next = after_dictionary(Err(failure), "word", ai);
            assert!(matches!(
                next,
                Next::Show(View::Message { ask_ai: false, .. })
            ));
        }
    }

    #[test]
    fn unticked_never_leads_to_ai_even_with_a_key() {
        assert_dictionary_only(ai_allowed(false, || panic!("the key was looked up")));
    }

    #[test]
    fn ticked_without_a_key_never_leads_to_ai() {
        assert_dictionary_only(ai_allowed(true, || false));
    }

    #[test]
    fn ticked_with_a_key_asks_ai_about_missing_words_and_offers_it_otherwise() {
        let ai = ai_allowed(true, || true);
        let missing = after_dictionary(dictionary::recorded(MISSING, "zzqxv"), "zzqxv", ai);
        assert!(matches!(missing, Next::AskAi));
        let found = after_dictionary(dictionary::recorded(FOUND, "trivial"), "trivial", ai);
        assert!(matches!(
            found,
            Next::Show(View::Dictionary { ask_ai: true, .. })
        ));
    }

    #[test]
    fn a_dictionary_failure_only_offers_ai() {
        for failure in FAILURES {
            let next = after_dictionary(Err(failure), "word", ai_allowed(true, || true));
            assert!(
                matches!(next, Next::Show(View::Message { ask_ai: true, .. })),
                "{failure:?}"
            );
        }
    }
}
