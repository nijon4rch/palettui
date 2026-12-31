//! Flatpak: point GTK_THEME at the generated theme and expose the GTK config read-only.

use super::Ctx;
use crate::paths::xdg_data;
use crate::util::{Ini, write_atomic};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Mutex;

pub static OVERRIDES_LOCK: Mutex<()> = Mutex::new(());

pub fn overrides_dir() -> PathBuf {
    xdg_data().join("flatpak/overrides")
}

pub fn backup_paths() -> Vec<PathBuf> {
    vec![overrides_dir()]
}

/// Add filesystem entries to an app's (or "global") override file.
pub fn add_filesystems(app: &str, entries: &[&str]) -> Result<bool> {
    let _g = OVERRIDES_LOCK.lock().unwrap();
    let path = overrides_dir().join(app);
    let mut ini = Ini::load(&path);
    let cur = ini.get("Context", "filesystems").unwrap_or_default();
    let mut list: Vec<String> = cur.split(';').filter(|s| !s.is_empty()).map(String::from).collect();
    let mut changed = false;
    for e in entries {
        if !list.iter().any(|x| x == e) {
            list.push(e.to_string());
            changed = true;
        }
    }
    if changed {
        ini.set("Context", "filesystems", &format!("{};", list.join(";")));
        write_atomic(&path, ini.to_string().as_bytes())?;
    }
    Ok(changed)
}

pub fn apply(ctx: &Ctx) -> Result<String> {
    let theme = &ctx.cfg.gtk.output_name;
    let mut fs: Vec<&str> = vec!["~/.themes:ro"];
    if ctx.cfg.flatpak.expose_gtk_config {
        fs.extend(["xdg-config/gtk-3.0:ro", "xdg-config/gtk-4.0:ro"]);
    }
    // the existing "/home/<user>/.themes:ro" entry is equivalent to "~/.themes:ro"
    let home_themes = format!("{}/.themes:ro", crate::paths::home().display());
    let global = Ini::load(&overrides_dir().join("global"));
    let has_home = global.get("Context", "filesystems").is_some_and(|f| f.split(';').any(|x| x == home_themes));
    if has_home {
        fs.remove(0);
    }
    add_filesystems("global", &fs)?;

    let _g = OVERRIDES_LOCK.lock().unwrap();
    let mut updated = vec![];
    let dir = overrides_dir();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let mut ini = Ini::load(&e.path());
        if name == "global" || ini.get("Environment", "GTK_THEME").is_some() {
            if ini.get("Environment", "GTK_THEME").as_deref() != Some(theme.as_str()) {
                ini.set("Environment", "GTK_THEME", theme);
                write_atomic(&e.path(), ini.to_string().as_bytes())?;
            }
            updated.push(name);
        }
    }
    Ok(format!("GTK_THEME={theme} in {}", updated.join(", ")))
}
