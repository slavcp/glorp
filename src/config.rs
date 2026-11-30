use crate::utils;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
};

#[derive(Deserialize)]
struct SettingInfo {
    #[serde(default)]
    #[serde(rename = "defaultValue")]
    default_value: Value,
}

#[derive(Serialize, Deserialize)]
pub struct Config {
    data: HashMap<String, Value>,
}

fn load_defaults() -> HashMap<String, Value> {
    let defaults_json = include_str!("./cSettings.json");
    let settings_info: HashMap<String, SettingInfo> = serde_json::from_str(defaults_json).unwrap_or_default();
    settings_info.into_iter().map(|(key, info)| (key, info.default_value)).collect()
}

impl Config {
    pub fn defaults() -> Config {
        Config { data: load_defaults() }
    }

    pub fn load() -> anyhow::Result<Config> {
        let client_dir = utils::settings_dir()?;
        fs::create_dir_all(&client_dir).context("failed to create settings directory")?;

        let settings_path = client_dir.join("settings.json");
        let defaults = load_defaults();

        let mut settings_file = OpenOptions::new()
            .write(true)
            .read(true)
            .create(true)
            .truncate(false)
            .open(&settings_path)
            .with_context(|| format!("failed to open {}", settings_path.display()))?;

        if settings_file.metadata()?.len() == 0 {
            let defaults_json = serde_json::to_string_pretty(&defaults)?;
            settings_file.write_all(defaults_json.as_bytes()).ok();
        }

        let mut settings_string = String::new();
        settings_file.seek(SeekFrom::Start(0))?;
        settings_file.read_to_string(&mut settings_string)?;

        let mut data = match serde_json::from_str::<HashMap<String, Value>>(&settings_string) {
            Ok(data) => data,
            Err(e) => {
                eprintln!("failed to parse settings.json, resetting to defaults: {e}");
                defaults.clone()
            }
        };

        for (key, default_value) in defaults {
            data.entry(key).or_insert(default_value);
        }

        Ok(Config { data })
    }

    pub fn get<T: serde::de::DeserializeOwned>(&self, setting: &str) -> Option<T> {
        self.data.get(setting).and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn set<T: serde::Serialize>(&mut self, setting: &str, value: T) {
        if let Ok(value) = serde_json::to_value(value) {
            self.data.insert(setting.to_string(), value);
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let settings_path = utils::settings_dir()?.join("settings.json");
        let settings_string = serde_json::to_string_pretty(&self.data)?;
        fs::write(&settings_path, settings_string).with_context(|| format!("failed to write {}", settings_path.display()))?;
        Ok(())
    }
}
