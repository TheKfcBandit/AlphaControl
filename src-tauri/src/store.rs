//! Settings and presets, kept as small JSON files in the app's config folder.

use std::fs;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use serde::{de::DeserializeOwned, Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Look for the camera on start and whenever it goes away.
    pub auto_connect: bool,
    /// How often to ask the camera for its settings, in milliseconds.
    pub poll_ms: u64,
    /// Keep the window above other windows.
    pub always_on_top: bool,
    /// Where stills handed over by the camera are saved. Empty means
    /// Pictures/AlphaControl.
    pub capture_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_connect: true,
            poll_ms: 1000,
            always_on_top: false,
            capture_dir: String::new(),
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.poll_ms = self.poll_ms.clamp(250, 10_000);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresetValue {
    /// Setting key, e.g. "iso".
    pub key: String,
    pub value: i64,
    /// The value as shown when the preset was saved, e.g. "1/60".
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub values: Vec<PresetValue>,
}

/// Settings a preset remembers, in the order they are applied. White
/// balance comes before colour temperature because the camera only accepts
/// a temperature once white balance is set to use one.
pub const PRESET_KEYS: &[&str] = &[
    "wb",
    "colortemp",
    "wbshiftab",
    "wbshiftgm",
    "pictureeffect",
    "dro",
    "metering",
    "focusmode",
    "focusarea",
    "shutter",
    "fnumber",
    "iso",
    "expcomp",
];

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn read<T: DeserializeOwned + Default>(&self, file: &str) -> T {
        fs::read(self.dir.join(file))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write<T: Serialize>(&self, file: &str, value: &T) -> Result<(), String> {
        let save = || -> std::io::Result<()> {
            fs::create_dir_all(&self.dir)?;
            // Write beside the target and rename, so a crash mid-write
            // cannot leave a half-written file behind.
            let path = self.dir.join(file);
            let temp = self.dir.join(format!("{file}.tmp"));
            fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
            fs::rename(temp, path)
        };
        save().map_err(|e| format!("Could not save {file}: {e}"))
    }

    pub fn settings(&self) -> Settings {
        self.read::<Settings>("settings.json").sanitized()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        self.write("settings.json", settings)
    }

    pub fn presets(&self) -> Vec<Preset> {
        self.read("presets.json")
    }

    /// Add a preset, replacing any with the same name.
    pub fn save_preset(&self, preset: Preset) -> Result<Vec<Preset>, String> {
        let mut presets = self.presets();
        match presets.iter_mut().find(|p| p.name == preset.name) {
            Some(existing) => *existing = preset,
            None => presets.push(preset),
        }
        self.write("presets.json", &presets)?;
        Ok(presets)
    }

    pub fn delete_preset(&self, name: &str) -> Result<Vec<Preset>, String> {
        let mut presets = self.presets();
        presets.retain(|p| p.name != name);
        self.write("presets.json", &presets)?;
        Ok(presets)
    }

    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> Store {
        let dir =
            std::env::temp_dir().join(format!("alphacontrol-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::new(dir)
    }

    #[test]
    fn settings_default_when_missing_or_corrupt() {
        let store = temp_store("settings");
        assert_eq!(store.settings(), Settings::default());
        fs::create_dir_all(store.dir()).unwrap();
        fs::write(store.dir().join("settings.json"), b"{not json").unwrap();
        assert_eq!(store.settings(), Settings::default());
        // Unknown and missing fields are tolerated; silly values are clamped.
        fs::write(
            store.dir().join("settings.json"),
            br#"{"pollMs": 1, "future": true}"#,
        )
        .unwrap();
        let s = store.settings();
        assert_eq!(s.poll_ms, 250);
        assert!(s.auto_connect);
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn presets_are_replaced_by_name() {
        let store = temp_store("presets");
        let preset = |iso: i64| Preset {
            name: "Evening".into(),
            values: vec![PresetValue {
                key: "iso".into(),
                value: iso,
                label: iso.to_string(),
            }],
        };
        assert_eq!(store.save_preset(preset(800)).unwrap().len(), 1);
        let presets = store.save_preset(preset(1600)).unwrap();
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].values[0].value, 1600);
        assert_eq!(store.presets(), presets);
        assert!(store.delete_preset("Evening").unwrap().is_empty());
        let _ = fs::remove_dir_all(store.dir());
    }
}
