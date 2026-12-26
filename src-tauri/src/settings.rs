//! Settings that are not secret, kept in a JSON file. The API key is never part of them: see
//! [`secrets`](crate::secrets).

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::{ai, shortcut};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    /// Whether the user has turned AI lookups on. They also need a key.
    pub use_ai: bool,
    pub model: String,
    pub shortcut: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            use_ai: false,
            model: ai::MODELS[0].id.into(),
            shortcut: shortcut::DEFAULT.into(),
        }
    }
}

impl Settings {
    /// Reads the file. Anything missing or unusable gets its default.
    pub fn load(path: &Path) -> Self {
        let mut settings: Self = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if ai::model(&settings.model).is_none() {
            settings.model = Self::default().model;
        }
        if shortcut::parse(&settings.shortcut).is_err() {
            settings.shortcut = Self::default().shortcut;
        }
        settings
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        // Replacing the file in one step means a crash can't leave half of it.
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_string_pretty(self)?)?;
        fs::rename(&temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip_and_bad_files() {
        let folder = std::env::temp_dir().join(format!("hover-test-{}", std::process::id()));
        let path = folder.join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());

        assert!(
            !Settings::default().use_ai,
            "AI is off until the user turns it on"
        );

        let changed = Settings {
            use_ai: true,
            model: "claude-opus-5-6".into(),
            shortcut: "Ctrl+Alt+M".into(),
        };
        changed.save(&path).unwrap();
        changed.save(&path).unwrap(); // replaces the existing file
        assert_eq!(Settings::load(&path), changed);

        fs::write(&path, r#"{"model":"retired-model","shortcut":"D"}"#).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        // A file from before the AI switch existed leaves AI off.
        fs::write(&path, r#"{"model":"claude-opus-5-6"}"#).unwrap();
        assert!(!Settings::load(&path).use_ai);
        fs::write(&path, "{").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::remove_dir_all(&folder).unwrap();
    }
}
