//! Settings and presets, kept in one JSON file next to the program.
//!
//! A portable copy writes this one file and nothing else: no registry keys,
//! no folders elsewhere. Deleting the exe and the file removes it
//! completely. An installed copy keeps the file in the user's settings
//! folder instead; see [`path_for`].

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::update::Mode;

pub const FILE_NAME: &str = "AlphaControl.json";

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
    /// Use the Bluetooth link for what USB cannot do.
    pub bluetooth: bool,
    /// The camera paired for Bluetooth, as its address.
    pub bluetooth_address: Option<u64>,
    pub bluetooth_name: String,
    /// Zoom speed over Bluetooth, 0.0 to 1.0.
    pub zoom_speed: f32,
    /// Tips the user has closed for good.
    pub dismissed: Vec<String>,
    /// Ask GitHub on start whether a newer release exists.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_connect: true,
            poll_ms: 1000,
            always_on_top: false,
            capture_dir: String::new(),
            bluetooth: false,
            bluetooth_address: None,
            bluetooth_name: String::new(),
            zoom_speed: 0.35,
            dismissed: Vec::new(),
            check_updates: true,
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.poll_ms = self.poll_ms.clamp(250, 10_000);
        self.zoom_speed = if self.zoom_speed.is_finite() {
            self.zoom_speed.clamp(0.0, 1.0)
        } else {
            0.35
        };
        self
    }

    pub fn capture_dir(&self) -> PathBuf {
        if !self.capture_dir.trim().is_empty() {
            return PathBuf::from(self.capture_dir.trim());
        }
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join("Pictures").join("AlphaControl")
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
/// a temperature once white balance is set to use one, and ISO comes before
/// exposure compensation because in M that needs ISO Auto.
pub const PRESET_KEYS: &[&str] = &[
    "wb",
    "colortemp",
    "wbshiftab",
    "wbshiftgm",
    "pictureeffect",
    "creativestyle",
    "pictureprofile",
    "dro",
    "metering",
    "focusmode",
    "focusarea",
    "shutter",
    "fnumber",
    "iso",
    "expcomp",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Document {
    settings: Settings,
    presets: Vec<Preset>,
}

pub struct Store {
    path: PathBuf,
    document: Document,
}

fn can_write_in(dir: &Path) -> bool {
    let probe = dir.join(".alphacontrol-write-test");
    let ok = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(probe);
    ok
}

fn user_config_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/AlphaControl");
        }
    }
    let config = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default();
    config.join("AlphaControl")
}

/// Where the settings file lives for a copy running from `exe_dir`.
///
/// A portable copy keeps it next to the program, so the folder can be moved
/// or deleted as one thing. An installed copy keeps it in the user's
/// settings folder, where it survives updates and the uninstaller can find
/// it. A portable copy in a folder it cannot write to falls back to the
/// same place.
pub fn path_for(exe_dir: Option<&Path>, mode: Mode) -> PathBuf {
    if let (Some(dir), Mode::Portable) = (exe_dir, mode) {
        if dir.join(FILE_NAME).exists() || can_write_in(dir) {
            return dir.join(FILE_NAME);
        }
    }
    user_config_dir().join(FILE_NAME)
}

pub fn default_path() -> PathBuf {
    if let Some(path) = std::env::var_os("ALPHACONTROL_CONFIG") {
        return PathBuf::from(path);
    }
    if cfg!(target_os = "macos") {
        // The executable sits inside the application bundle there.
        return user_config_dir().join(FILE_NAME);
    }
    path_for(crate::update::exe_dir().as_deref(), crate::update::mode())
}

impl Store {
    pub fn open(path: PathBuf) -> Self {
        let mut document: Document = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        document.settings = document.settings.sanitized();
        Self { path, document }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn save(&self) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            // Write beside the target and rename, so a crash mid-write
            // cannot leave a half-written file behind.
            let temp = self.path.with_extension("json.tmp");
            fs::write(&temp, serde_json::to_vec_pretty(&self.document)?)?;
            fs::rename(temp, &self.path)
        };
        write().map_err(|e| format!("Could not save {}: {e}", self.path.display()))
    }

    pub fn settings(&self) -> &Settings {
        &self.document.settings
    }

    pub fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut next = self.document.settings.clone();
        change(&mut next);
        let next = next.sanitized();
        if next == self.document.settings {
            return Ok(());
        }
        self.document.settings = next;
        self.save()
    }

    pub fn presets(&self) -> &[Preset] {
        &self.document.presets
    }

    /// Add a preset, replacing one of the same name.
    pub fn save_preset(&mut self, preset: Preset) -> Result<(), String> {
        match self
            .document
            .presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&preset.name))
        {
            Some(existing) => *existing = preset,
            None => self.document.presets.push(preset),
        }
        self.save()
    }

    /// Where presets saved as files live: a `presets` folder beside the
    /// settings file.
    pub fn presets_dir(&self) -> PathBuf {
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
            .join("presets")
    }

    /// Write one preset to its own file, to keep, copy or share.
    pub fn export_preset(&self, name: &str) -> Result<PathBuf, String> {
        let preset = self
            .presets()
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| format!("There is no preset called \"{name}\"."))?;
        let dir = self.presets_dir();
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.join(format!("{}.json", safe.trim()));
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(&dir)?;
            fs::write(&path, serde_json::to_vec_pretty(preset).unwrap_or_default())
        };
        write().map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(path)
    }

    /// Take in every preset file from the presets folder. A file replaces a
    /// preset of the same name. Returns how many were read.
    pub fn import_presets(&mut self) -> Result<usize, String> {
        let Ok(entries) = fs::read_dir(self.presets_dir()) else {
            return Ok(0);
        };
        let mut count = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let preset = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Preset>(&bytes).ok());
            if let Some(preset) = preset.filter(|p| !p.name.trim().is_empty()) {
                self.save_preset(preset)?;
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn delete_preset(&mut self, name: &str) -> Result<(), String> {
        self.document.presets.retain(|p| p.name != name);
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("alphacontrol-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join(FILE_NAME)
    }

    #[test]
    fn a_preset_goes_to_a_file_and_comes_back() {
        let path = temp_file("preset-file");
        let mut store = Store::open(path.clone());
        store
            .save_preset(Preset {
                name: "Desk: evening".into(),
                values: vec![PresetValue {
                    key: "iso".into(),
                    value: 800,
                    label: "800".into(),
                }],
            })
            .unwrap();
        let file = store.export_preset("Desk: evening").unwrap();
        assert_eq!(file.file_name().unwrap(), "Desk_ evening.json");
        store.delete_preset("Desk: evening").unwrap();
        assert!(store.presets().is_empty());
        assert_eq!(store.import_presets().unwrap(), 1);
        assert_eq!(store.presets()[0].values[0].value, 800);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn everything_lives_in_one_file() {
        let path = temp_file("one-file");
        let mut store = Store::open(path.clone());
        assert_eq!(store.settings(), &Settings::default());
        store
            .update_settings(|s| {
                s.always_on_top = true;
                s.poll_ms = 5;
            })
            .unwrap();
        store
            .save_preset(Preset {
                name: "Desk".into(),
                values: vec![PresetValue {
                    key: "iso".into(),
                    value: 800,
                    label: "800".into(),
                }],
            })
            .unwrap();

        let dir = path.parent().unwrap().to_path_buf();
        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(files, [FILE_NAME]);

        let reopened = Store::open(path);
        assert!(reopened.settings().always_on_top);
        assert_eq!(reopened.settings().poll_ms, 250, "clamped to a sane rate");
        assert_eq!(reopened.presets()[0].name, "Desk");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_a_preset_again_replaces_it() {
        let path = temp_file("replace");
        let mut store = Store::open(path.clone());
        let preset = |value| Preset {
            name: "Call".into(),
            values: vec![PresetValue {
                key: "iso".into(),
                value,
                label: value.to_string(),
            }],
        };
        store.save_preset(preset(100)).unwrap();
        store.save_preset(preset(400)).unwrap();
        assert_eq!(store.presets().len(), 1);
        assert_eq!(store.presets()[0].values[0].value, 400);
        store.delete_preset("Call").unwrap();
        assert!(Store::open(path.clone()).presets().is_empty());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_damaged_file_falls_back_to_defaults() {
        let path = temp_file("damaged");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{ not json").unwrap();
        assert_eq!(Store::open(path.clone()).settings(), &Settings::default());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
