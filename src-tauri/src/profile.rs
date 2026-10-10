use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Proxy {
    pub kind: String, // "none" | "http" | "socks5"
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl Default for Proxy {
    fn default() -> Self {
        Self {
            kind: "none".into(),
            host: String::new(),
            port: 0,
            username: String::new(),
            password: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Fingerprint {
    pub os: String,
    pub user_agent: String,
    pub platform: String,
    pub ua_platform: String,
    pub ua_full_version: String,
    pub languages: Vec<String>,
    pub locale: String,
    pub timezone: String,
    pub screen_w: u32,
    pub screen_h: u32,
    pub pixel_ratio: f32,
    pub hardware_concurrency: u32,
    pub device_memory: u32,
    pub webgl_vendor: String,
    pub webgl_renderer: String,
    pub fonts: Vec<String>,
    pub canvas_noise_seed: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub notes: String,
    /// "" (sem status) | "ready" | "testing" | "blocked"
    pub status: String,
    pub tags: Vec<String>,
    pub proxy: Proxy,
    pub fingerprint: Fingerprint,
    pub created_at: String,
}

fn store_path(base: &Path) -> PathBuf {
    base.join("profiles.json")
}

pub fn load_all(base: &Path) -> Vec<Profile> {
    match fs::read_to_string(store_path(base)) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_all(base: &Path, items: &[Profile]) -> std::io::Result<()> {
    fs::create_dir_all(base)?;
    let data = serde_json::to_string_pretty(items)
        .unwrap_or_else(|_| "[]".to_string());
    fs::write(store_path(base), data)
}
