//! Profiles and preferences, stored as JSON in the app config directory.

use std::fs;
use std::path::Path;

use lazyaf_engine::{Combo, Job};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub job: Job,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub toggle: Combo,
    pub pick: Combo,
    pub record: Combo,
}

impl Default for Hotkeys {
    fn default() -> Self {
        // F6, F7, F8.
        Self {
            toggle: Combo::key(0x75),
            pick: Combo::key(0x76),
            record: Combo::key(0x77),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub hotkeys: Hotkeys,
    /// Run only while the toggle hotkey is held down.
    pub hold_to_run: bool,
    pub always_on_top: bool,
    pub close_to_tray: bool,
    pub theme: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            hotkeys: Hotkeys::default(),
            hold_to_run: false,
            always_on_top: false,
            close_to_tray: false,
            theme: "dark".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub profiles: Vec<Profile>,
    pub active: String,
    pub prefs: Prefs,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: vec![Profile {
                id: "default".into(),
                name: "Default".into(),
                job: Job::default(),
            }],
            active: "default".into(),
            prefs: Prefs::default(),
        }
    }
}

impl Config {
    /// The job the start button and hotkey run.
    pub fn job(&self) -> Job {
        self.profiles
            .iter()
            .find(|p| p.id == self.active)
            .or(self.profiles.first())
            .map(|p| p.job.clone())
            .unwrap_or_default()
    }

    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(c) if !c.profiles.is_empty() => c,
            _ => {
                // Keep the unreadable file so nothing is silently lost.
                let _ = fs::rename(path, path.with_extension("broken.json"));
                Self::default()
            }
        }
    }

    pub fn store(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // Write then rename, so a crash cannot leave a half-written file.
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}
