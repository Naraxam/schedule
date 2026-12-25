//! Per-PC settings: which spreadsheets to use. No secrets live here.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Link {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub data_sheet: Option<Link>,
    pub publish_sheet: Option<Link>,
    pub auto_publish: bool,
    /// Changes saved to the data sheet but not yet to the published one.
    pub unpublished: bool,
    pub last_published: Option<String>,
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("EmployeeSchedulerDesktop").join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = path().ok_or("APPDATA isn't set")?;
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().expect("has a parent"))?;
            let temp = path.with_extension("tmp");
            std::fs::write(&temp, serde_json::to_string_pretty(self).expect("plain struct"))?;
            std::fs::rename(&temp, &path)
        };
        write().map_err(|e| format!("Couldn't save settings: {e}"))
    }
}
