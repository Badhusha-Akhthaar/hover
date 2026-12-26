//! Checks, names and registers the global shortcut.

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

#[cfg(target_os = "macos")]
pub const DEFAULT: &str = "Cmd+Shift+D";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT: &str = "Ctrl+Shift+D";

/// Reads a shortcut such as `Ctrl+Shift+D` or `Ctrl+Shift+KeyD`.
pub fn parse(text: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = text
        .parse()
        .map_err(|_| "Hover can't use that key. Try a letter, a digit or a function key.")?;
    let main = Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER;
    if !shortcut.mods.intersects(main) {
        return Err("Include Ctrl, Alt or Cmd, so that normal typing still works.".into());
    }
    let copies = shortcut.mods == Modifiers::CONTROL || shortcut.mods == Modifiers::SUPER;
    if copies && matches!(shortcut.key, Code::KeyC | Code::Insert) {
        return Err("That is the copy shortcut, which Hover needs itself. Choose another.".into());
    }
    Ok(shortcut)
}

/// The name to show and store, such as `Ctrl+Shift+D`.
pub fn name(shortcut: &Shortcut) -> String {
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Super"
    };
    let mut parts: Vec<String> = [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::SUPER, command),
    ]
    .iter()
    .filter(|(modifier, _)| shortcut.mods.contains(*modifier))
    .map(|(_, name)| (*name).to_string())
    .collect();
    let key = shortcut.key.to_string();
    let short = key
        .strip_prefix("Key")
        .or_else(|| key.strip_prefix("Digit"));
    parts.push(short.unwrap_or(&key).to_string());
    parts.join("+")
}

pub fn register(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    app.global_shortcut().register(shortcut).map_err(|error| {
        let name = name(&shortcut);
        // The plugin passes the reason on as text only.
        if error.to_string().contains("already registered") {
            format!("Another app already uses {name}. Choose a different shortcut.")
        } else {
            format!("Your system didn't let Hover use {name}. Choose a different shortcut.")
        }
    })
}

/// Registers `new` before giving up `old`, so a failure leaves the old one working.
pub fn replace(app: &AppHandle, old: Option<Shortcut>, new: Shortcut) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    if shortcuts.is_registered(new) {
        return Ok(());
    }
    register(app, new)?;
    if let Some(old) = old.filter(|old| shortcuts.is_registered(*old)) {
        let _ = shortcuts.unregister(old);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stable() {
        for (typed, expected) in [
            ("Ctrl+Shift+KeyD", "Ctrl+Shift+D"),
            ("Shift+Alt+Digit4", "Alt+Shift+4"),
            ("Ctrl+F9", "Ctrl+F9"),
            ("Ctrl+Space", "Ctrl+Space"),
        ] {
            let shortcut = parse(typed).unwrap();
            assert_eq!(name(&shortcut), expected);
            assert_eq!(parse(expected).unwrap(), shortcut, "{expected} reads back");
        }
        assert_eq!(name(&parse(DEFAULT).unwrap()), DEFAULT);
    }

    #[test]
    fn rejects_shortcuts_that_break_typing_or_copying() {
        for bad in [
            "D",
            "Shift+D",
            "Ctrl+C",
            "Ctrl+Insert",
            "Ctrl+",
            "Ctrl",
            "",
            "Ctrl+Nope",
        ] {
            assert!(parse(bad).is_err(), "{bad} was accepted");
        }
        assert!(parse("Ctrl+Shift+C").is_ok());
    }
}
