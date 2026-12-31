//! Backups of everything themechanger touches. The first backup is the *baseline*: the
//! pristine themes every apply is re-rendered from.

use crate::config::{Config, tilde};
use crate::paths::{data_dir, expand, rel_to_home};
use crate::util::{copy_tree, exists_any, remove_any, run};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const GSETTINGS_KEYS: &[(&str, &str)] = &[
    ("org.gnome.desktop.interface", "gtk-theme"),
    ("org.gnome.desktop.interface", "color-scheme"),
    ("org.gnome.desktop.interface", "accent-color"),
];

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Manifest {
    pub id: String,
    #[serde(default)]
    pub note: String,
    /// Paths (with `~/`) that existed and were copied.
    pub paths: Vec<String>,
    /// "schema key" -> value as printed by `gsettings get`
    #[serde(default)]
    pub gsettings: BTreeMap<String, String>,
}

pub fn backups_dir() -> PathBuf {
    data_dir().join("backups")
}

fn baseline_marker() -> PathBuf {
    data_dir().join("baseline")
}

pub fn baseline_id() -> Option<String> {
    let id = std::fs::read_to_string(baseline_marker()).ok()?.trim().to_string();
    backups_dir().join(&id).join("manifest.toml").exists().then_some(id)
}

/// Root of the baseline backup's files (`<backup>/files`).
pub fn baseline_root() -> Option<PathBuf> {
    baseline_id().map(|id| backups_dir().join(id).join("files"))
}

pub fn list() -> Vec<Manifest> {
    let mut v: Vec<Manifest> = std::fs::read_dir(backups_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| toml::from_str(&std::fs::read_to_string(e.path().join("manifest.toml")).ok()?).ok())
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

fn new_id() -> String {
    let base = run("date", &["+%Y%m%d-%H%M%S"]).map(|s| s.trim().to_string()).unwrap_or_else(|| {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        t.as_secs().to_string()
    });
    let mut id = base.clone();
    let mut n = 1;
    while backups_dir().join(&id).exists() {
        n += 1;
        id = format!("{base}-{n}");
    }
    id
}

/// Create a backup of all target paths. Becomes the baseline if none exists (or `as_baseline`).
pub fn create(cfg: &Config, note: &str, as_baseline: bool) -> Result<Manifest> {
    let id = new_id();
    let root = backups_dir().join(&id);
    let files = root.join("files");
    std::fs::create_dir_all(&files)?;
    let mut paths: Vec<PathBuf> = crate::targets::backup_paths(cfg);
    paths.sort();
    paths.dedup();
    // drop paths contained in other listed paths
    let all = paths.clone();
    paths.retain(|p| !all.iter().any(|q| q != p && p.starts_with(q)));

    let results: Vec<Result<Option<String>>> = {
        use rayon::prelude::*;
        paths
            .par_iter()
            .map(|p| {
                if !exists_any(p) {
                    return Ok(None);
                }
                copy_tree(p, &files.join(rel_to_home(p))).with_context(|| format!("backing up {}", p.display()))?;
                Ok(Some(tilde(p)))
            })
            .collect()
    };
    let mut saved = Vec::new();
    for r in results {
        if let Some(p) = r? {
            saved.push(p);
        }
    }
    let mut gs = BTreeMap::new();
    for (schema, key) in GSETTINGS_KEYS {
        if let Some(v) = run("gsettings", &["get", schema, key]) {
            gs.insert(format!("{schema} {key}"), v.trim().to_string());
        }
    }
    let m = Manifest { id: id.clone(), note: note.to_string(), paths: saved, gsettings: gs };
    std::fs::write(root.join("manifest.toml"), toml::to_string_pretty(&m)?)?;
    if as_baseline || baseline_id().is_none() {
        std::fs::write(baseline_marker(), &id)?;
    }
    Ok(m)
}

/// Make sure a baseline exists; creates one from the live system on first use.
pub fn ensure_baseline(cfg: &Config) -> Result<PathBuf> {
    if let Some(r) = baseline_root() {
        return Ok(r);
    }
    create(cfg, "baseline (first run)", true)?;
    baseline_root().context("baseline backup missing after creation")
}

/// Add paths that are not yet in the baseline (e.g. a newly enabled target).
pub fn extend_baseline(cfg: &Config) -> Result<Vec<String>> {
    let Some(id) = baseline_id() else { return Ok(vec![]) };
    let root = backups_dir().join(&id);
    let mpath = root.join("manifest.toml");
    let mut m: Manifest = toml::from_str(&std::fs::read_to_string(&mpath)?)?;
    let mut added = Vec::new();
    for p in crate::targets::backup_paths(cfg) {
        let t = tilde(&p);
        if m.paths.iter().any(|q| p.starts_with(expand(q))) || !exists_any(&p) {
            continue;
        }
        copy_tree(&p, &root.join("files").join(rel_to_home(&p)))?;
        m.paths.push(t.clone());
        added.push(t);
    }
    if !added.is_empty() {
        std::fs::write(&mpath, toml::to_string_pretty(&m)?)?;
    }
    Ok(added)
}

/// Restore a backup (default: the baseline).
pub fn restore(id: Option<&str>) -> Result<Manifest> {
    let id = match id {
        Some(i) => i.to_string(),
        None => baseline_id().context("no baseline backup exists")?,
    };
    let root = backups_dir().join(&id);
    let m: Manifest = toml::from_str(
        &std::fs::read_to_string(root.join("manifest.toml")).with_context(|| format!("backup '{id}' not found"))?,
    )?;
    for p in &m.paths {
        let live = expand(p);
        let src = root.join("files").join(rel_to_home(&live));
        if !exists_any(&src) {
            bail!("backup is missing {}", src.display());
        }
        if live.starts_with("/usr") {
            continue; // system themes were only copied as baseline sources
        }
        remove_any(&live)?;
        copy_tree(&src, &live)?;
    }
    for (k, v) in &m.gsettings {
        if let Some((schema, key)) = k.split_once(' ') {
            let v = v.trim_matches('\'');
            run("gsettings", &["set", schema, key, v]);
        }
    }
    crate::targets::reload_after_restore();
    Ok(m)
}

pub fn baseline_source(baseline: &Path, live: &Path) -> PathBuf {
    baseline.join(rel_to_home(live))
}
