//! Everything that gets themed.

mod discord;
mod flatpak;
mod gtk;
mod kitty;
mod kvantum;
mod nvim;
mod steam;
mod telegram;

use crate::backup;
use crate::config::Config;
use crate::palette::Palette;
use crate::recolor::{Mapper, Syntax, recolor};
use crate::util::exists_any;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub dst: &'a Palette,
    pub map: Mapper,
    pub baseline: PathBuf,
}

impl Ctx<'_> {
    /// The pristine (baseline) copy of a live path.
    pub fn source(&self, live: &Path) -> Result<PathBuf> {
        let p = backup::baseline_source(&self.baseline, live);
        if exists_any(&p) { Ok(p) } else { bail!("{} is not in the baseline backup (run `themechanger backup --extend`)", live.display()) }
    }

    /// Recolor a baseline text file and write it to `out`.
    pub fn recolor_file(&self, live_src: &Path, out: &Path, syn: Syntax) -> Result<usize> {
        let src = self.source(live_src)?;
        let text = std::fs::read_to_string(&src).with_context(|| format!("reading {}", src.display()))?;
        let (new, n) = recolor(&text, syn, &self.map);
        crate::util::write_atomic(out, new.as_bytes())?;
        Ok(n)
    }

    /// Recolor CSS files in place. Returns a summary of what was written.
    fn recolor_css_files(&self, paths: &[String]) -> Result<String> {
        let done: Vec<String> = files(paths)
            .iter()
            .map(|live| {
                let n = self.recolor_file(live, live, Syntax::Css)?;
                Ok(format!("{} ({n} colors)", crate::config::tilde(live)))
            })
            .collect::<Result<_>>()?;
        Ok(done.join(", "))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Gtk,
    Kvantum,
    Flatpak,
    Steam,
    Telegram,
    Discord,
    Nvim,
    Kitty,
}

impl Target {
    pub const ALL: [Target; 8] =
        [Target::Gtk, Target::Kvantum, Target::Flatpak, Target::Steam, Target::Telegram, Target::Discord, Target::Nvim, Target::Kitty];

    pub fn id(self) -> &'static str {
        match self {
            Target::Gtk => "gtk",
            Target::Kvantum => "kvantum",
            Target::Flatpak => "flatpak",
            Target::Steam => "steam",
            Target::Telegram => "telegram",
            Target::Discord => "discord",
            Target::Nvim => "nvim",
            Target::Kitty => "kitty",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Target::Gtk => "GTK 2/3/4 + libadwaita",
            Target::Kvantum => "Kvantum + qt5ct/qt6ct",
            Target::Flatpak => "Flatpak overrides",
            Target::Steam => "Steam (Adwaita-for-Steam)",
            Target::Telegram => "Telegram (.tdesktop-theme)",
            Target::Discord => "Discord (Vesktop/BetterDiscord)",
            Target::Nvim => "Neovim",
            Target::Kitty => "Kitty",
        }
    }

    pub fn from_id(s: &str) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.id() == s)
    }

    pub fn enabled(self, cfg: &Config) -> bool {
        match self {
            Target::Gtk => cfg.gtk.enabled,
            Target::Kvantum => cfg.kvantum.enabled,
            Target::Flatpak => cfg.flatpak.enabled,
            Target::Steam => cfg.steam.enabled,
            Target::Telegram => cfg.telegram.enabled,
            Target::Discord => cfg.discord.enabled,
            Target::Nvim => cfg.nvim.enabled,
            Target::Kitty => cfg.kitty.enabled,
        }
    }

    pub fn set_enabled(self, cfg: &mut Config, on: bool) {
        match self {
            Target::Gtk => cfg.gtk.enabled = on,
            Target::Kvantum => cfg.kvantum.enabled = on,
            Target::Flatpak => cfg.flatpak.enabled = on,
            Target::Steam => cfg.steam.enabled = on,
            Target::Telegram => cfg.telegram.enabled = on,
            Target::Discord => cfg.discord.enabled = on,
            Target::Nvim => cfg.nvim.enabled = on,
            Target::Kitty => cfg.kitty.enabled = on,
        }
    }

    pub fn backup_paths(self, cfg: &Config) -> Vec<PathBuf> {
        match self {
            Target::Gtk => gtk::backup_paths(cfg),
            Target::Kvantum => kvantum::backup_paths(cfg),
            Target::Flatpak => flatpak::backup_paths(),
            Target::Steam => files(&cfg.steam.files),
            Target::Telegram => vec![],
            Target::Discord => files(&cfg.discord.files),
            Target::Nvim => files(&cfg.nvim.files),
            Target::Kitty => vec![crate::paths::expand(&cfg.kitty.file)],
        }
    }

    pub fn apply(self, ctx: &Ctx) -> Result<String> {
        match self {
            Target::Gtk => gtk::apply(ctx),
            Target::Kvantum => kvantum::apply(ctx),
            Target::Flatpak => flatpak::apply(ctx),
            Target::Steam => steam::apply(ctx),
            Target::Telegram => telegram::apply(ctx),
            Target::Discord => discord::apply(ctx),
            Target::Nvim => nvim::apply(ctx),
            Target::Kitty => kitty::apply(ctx),
        }
    }
}

pub fn files(v: &[String]) -> Vec<PathBuf> {
    v.iter().map(|s| crate::paths::expand(s)).collect()
}

pub fn backup_paths(cfg: &Config) -> Vec<PathBuf> {
    // everything that could be touched, enabled or not, so enabling later is safe
    Target::ALL.iter().flat_map(|t| t.backup_paths(cfg)).collect()
}

pub struct Report {
    pub target: Target,
    pub result: Result<String>,
    pub millis: u128,
}

/// Apply `dst` to the selected targets in parallel.
pub fn apply(cfg: &Config, dst: &Palette, only: &[Target]) -> Result<Vec<Report>> {
    let baseline = backup::ensure_baseline(cfg)?;
    let _ = backup::extend_baseline(cfg, false);
    let src = crate::palette::resolve(&cfg.baseline_palette).unwrap_or_else(|_| Palette::original_pink());
    let ctx = Ctx { cfg, dst, map: Mapper::new(&src, dst), baseline };
    let targets: Vec<Target> =
        Target::ALL.into_iter().filter(|t| if only.is_empty() { t.enabled(cfg) } else { only.contains(t) }).collect();
    use rayon::prelude::*;
    let reports: Vec<Report> = targets
        .par_iter()
        .map(|&t| {
            let start = Instant::now();
            let result = t.apply(&ctx);
            Report { target: t, result, millis: start.elapsed().as_millis() }
        })
        .collect();
    // remember what is applied
    if reports.iter().any(|r| r.result.is_ok()) {
        let mut cur = dst.clone();
        if cur.name.is_empty() {
            cur.name = "current".into();
        }
        cur.save(&crate::palette::current_path())?;
    }
    Ok(reports)
}

/// The palette that is currently applied (if any).
pub fn current_palette() -> Option<Palette> {
    Palette::load(&crate::palette::current_path()).ok()
}

pub fn reload_after_restore() {
    kitty::reload();
    gtk::reload_running(None);
}
