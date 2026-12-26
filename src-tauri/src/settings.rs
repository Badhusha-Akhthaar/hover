//! Settings that are not secret, kept in a JSON file. The API key is never part of them: see
//! [`secrets`](crate::secrets).

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::{lookup, shortcut};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub model: String,
    pub shortcut: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model: lookup::DEFAULT_MODEL.into(),
            shortcut: shortcut::DEFAULT.into(),
        }
    }
}

pub fn is_known_model(model: &str) -> bool {
    lookup::MODELS.iter().any(|(id, _)| *id == model)
}

impl Settings {
    /// Reads the file. Anything missing or unusable gets its default.
    pub fn load(path: &Path) -> Self {
        let mut settings: Self = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if !is_known_model(&settings.model) {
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

        let changed = Settings {
            model: "claude-opus-5-6".into(),
            shortcut: "Ctrl+Alt+M".into(),
        };
        changed.save(&path).unwrap();
        changed.save(&path).unwrap(); // replaces the existing file
        assert_eq!(Settings::load(&path), changed);

        fs::write(&path, r#"{"model":"retired-model","shortcut":"D"}"#).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::write(&path, "{").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::remove_dir_all(&folder).unwrap();
    }
}
