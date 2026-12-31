//! Well-known locations.

use std::path::PathBuf;
use std::sync::OnceLock;

pub fn home() -> &'static PathBuf {
    static H: OnceLock<PathBuf> = OnceLock::new();
    H.get_or_init(|| dirs::home_dir().expect("no home directory"))
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("themechanger")
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share")).join("themechanger")
}

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(|| home().join(".cache")).join("themechanger")
}

pub fn xdg_config() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home().join(".config"))
}

pub fn xdg_data() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share"))
}

/// Expand a leading `~/`.
pub fn expand(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") { home().join(rest) } else { PathBuf::from(p) }
}

/// Path relative to $HOME (for backups), or the absolute path without its leading `/` under `_root`.
pub fn rel_to_home(p: &std::path::Path) -> PathBuf {
    match p.strip_prefix(home()) {
        Ok(r) => r.to_path_buf(),
        Err(_) => PathBuf::from("_root").join(p.strip_prefix("/").unwrap_or(p)),
    }
}
