use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub output_dir: Option<PathBuf>,
    pub overwrite: bool,
    pub theme: ThemeChoice,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_dir: None,
            overwrite: false,
            theme: ThemeChoice::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    Light,
    Dark,
    #[default]
    System,
}

impl Settings {
    pub fn load() -> Self {
        ProjectDirs::from("com", "UltraConverter", "UltraConverter")
            .and_then(|dirs| fs::read(dirs.config_dir().join("settings.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let Some(dirs) = ProjectDirs::from("com", "UltraConverter", "UltraConverter") else {
            return;
        };
        if fs::create_dir_all(dirs.config_dir()).is_ok() {
            if let Ok(data) = serde_json::to_vec_pretty(self) {
                let _ = fs::write(dirs.config_dir().join("settings.json"), data);
            }
        }
    }
}
