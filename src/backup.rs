//! Backups of everything themechanger touches. The first backup is the *baseline*: the
//! pristine themes every apply is re-rendered from.

use crate::config::{Config, tilde};
use crate::paths::{data_dir, expand, rel_to_home};
use crate::util::{copy_tree, exists_any, remove_any, run, write_atomic};
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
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
    /// Paths that did not exist at that time; restoring removes them again.
    #[serde(default)]
    pub absent: Vec<String>,
    /// "schema key" -> value as printed by `gsettings get`
    #[serde(default)]
    pub gsettings: BTreeMap<String, String>,
}

pub fn backups_dir() -> PathBuf {
    data_dir().join("backups")
}

/// Whether a new backup becomes the baseline.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    IfMissing,
    Replace,
    Never,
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

/// Create a backup of all target paths.
pub fn create(cfg: &Config, note: &str, baseline: Baseline) -> Result<Manifest> {
    snapshot(crate::targets::backup_paths(cfg), note, baseline)
}

fn snapshot(mut paths: Vec<PathBuf>, note: &str, baseline: Baseline) -> Result<Manifest> {
    let id = new_id();
    let root = backups_dir().join(&id);
    let files = root.join("files");
    std::fs::create_dir_all(&files)?;
    // drop duplicates and paths contained in other listed paths (parents sort first)
    paths.sort();
    paths.dedup_by(|p, kept| p.starts_with(kept));

    let (present, absent): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| exists_any(p));
    present.par_iter().try_for_each(|p| -> Result<()> {
        copy_tree(p, &files.join(rel_to_home(p))).with_context(|| format!("backing up {}", p.display()))?;
        Ok(())
    })?;
    let mut gsettings = BTreeMap::new();
    for (schema, key) in GSETTINGS_KEYS {
        if let Some(v) = run("gsettings", &["get", schema, key]) {
            gsettings.insert(format!("{schema} {key}"), v.trim().to_string());
        }
    }
    let tildes = |v: &[PathBuf]| v.iter().map(|p| tilde(p)).collect();
    let m = Manifest { id, note: note.to_string(), paths: tildes(&present), absent: tildes(&absent), gsettings };
    write_manifest(&m)?;
    if baseline == Baseline::Replace || (baseline == Baseline::IfMissing && baseline_id().is_none()) {
        write_atomic(&baseline_marker(), m.id.as_bytes())?;
    }
    Ok(m)
}

fn read_manifest(id: &str) -> Result<Manifest> {
    let path = backups_dir().join(id).join("manifest.toml");
    let s = std::fs::read_to_string(&path).with_context(|| format!("backup '{id}' not found"))?;
    toml::from_str(&s).with_context(|| format!("parsing {}", path.display()))
}

fn write_manifest(m: &Manifest) -> Result<()> {
    write_atomic(&backups_dir().join(&m.id).join("manifest.toml"), toml::to_string_pretty(m)?.as_bytes())?;
    Ok(())
}

/// Make sure a baseline exists; creates one from the live system on first use.
pub fn ensure_baseline(cfg: &Config) -> Result<PathBuf> {
    if let Some(r) = baseline_root() {
        return Ok(r);
    }
    create(cfg, "baseline (first run)", Baseline::Replace)?;
    baseline_root().context("baseline backup missing after creation")
}

/// Add paths that are not yet in the baseline (e.g. a newly enabled target).
///
/// Paths recorded as absent were created after the baseline, usually by themechanger itself, so
/// they are not pristine and only added with `include_absent`.
pub fn extend_baseline(cfg: &Config, include_absent: bool) -> Result<Vec<String>> {
    let Some(id) = baseline_id() else { return Ok(vec![]) };
    let mut m = read_manifest(&id)?;
    let files = backups_dir().join(&id).join("files");
    let mut added = Vec::new();
    for p in crate::targets::backup_paths(cfg) {
        let covers = |v: &[String]| v.iter().any(|q| p.starts_with(expand(q)));
        if covers(&m.paths) || (covers(&m.absent) && !include_absent) || !exists_any(&p) {
            continue;
        }
        copy_tree(&p, &files.join(rel_to_home(&p)))?;
        let t = tilde(&p);
        m.absent.retain(|q| *q != t);
        m.paths.push(t.clone());
        added.push(t);
    }
    if !added.is_empty() {
        write_manifest(&m)?;
    }
    Ok(added)
}

/// Restore a backup (default: the baseline). The state being replaced is backed up first, since
/// whole directories are swapped out. Returns the restored backup and that safety backup.
pub fn restore(id: Option<&str>) -> Result<(Manifest, Manifest)> {
    let id = match id {
        Some(i) => i.to_string(),
        None => baseline_id().context("no baseline backup exists")?,
    };
    let m = read_manifest(&id)?;
    let files = backups_dir().join(&id).join("files");
    // system themes were only copied as baseline sources
    let live = |v: &[String]| -> Vec<PathBuf> { v.iter().map(|p| expand(p)).filter(|p| !p.starts_with("/usr")).collect() };
    let (present, absent) = (live(&m.paths), live(&m.absent));

    // check everything before touching anything
    for p in &present {
        let src = files.join(rel_to_home(p));
        if !exists_any(&src) {
            bail!("backup is missing {}", src.display());
        }
    }
    let previous = snapshot([present.clone(), absent.clone()].concat(), &format!("before restoring {id}"), Baseline::Never)?;

    for p in &absent {
        remove_any(p)?;
    }
    for p in &present {
        remove_any(p)?;
        copy_tree(&files.join(rel_to_home(p)), p)?;
    }
    for (k, v) in &m.gsettings {
        if let Some((schema, key)) = k.split_once(' ') {
            run("gsettings", &["set", schema, key, v.trim_matches('\'')]);
        }
    }
    remove_any(&crate::palette::current_path())?;
    crate::targets::reload_after_restore();
    Ok((m, previous))
}

/// Where the pristine copy of `live` can be read.
pub fn baseline_source(baseline: &Path, live: &Path) -> PathBuf {
    let p = baseline.join(rel_to_home(live));
    // symlinks are backed up as symlinks; a relative one only resolves from its original place
    match std::fs::read_link(&p) {
        Ok(target) if !p.exists() => live.parent().unwrap_or(live).join(target),
        _ => p,
    }
}
