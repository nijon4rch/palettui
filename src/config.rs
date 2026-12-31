//! User configuration (`~/.config/themechanger/config.toml`), auto-detected on first run.

use crate::paths::{expand, home, xdg_config, xdg_data};
use crate::util::Ini;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Palette used as anchors for the backed-up themes ("original" = your pink setup).
    pub baseline_palette: String,
    pub gtk: Gtk,
    pub kvantum: Kvantum,
    pub flatpak: Flatpak,
    pub steam: Files,
    pub telegram: Telegram,
    pub discord: Files,
    pub nvim: Nvim,
    pub kitty: Kitty,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Gtk {
    pub enabled: bool,
    /// Theme whose layout is kept (read from the baseline backup).
    pub source_theme: String,
    /// Name of the generated theme.
    pub output_name: String,
    pub recolor_png_assets: bool,
    /// Add libadwaita named colors / CSS variables to the GTK4 stylesheet.
    pub adwaita: bool,
    /// Also write real copies into ~/.config/gtk-4.0 (needed by libadwaita & flatpaks).
    pub gtk4_user_css: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Kvantum {
    pub enabled: bool,
    pub source_theme: String,
    pub output_name: String,
    /// Use the GTK text/selection colors (pink text) instead of the theme's own.
    pub match_gtk: bool,
    /// qt5ct/qt6ct color scheme files to regenerate.
    pub qtct_color_files: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Flatpak {
    pub enabled: bool,
    pub expose_gtk_config: bool,
}

impl Default for Flatpak {
    fn default() -> Self {
        Flatpak { enabled: true, expose_gtk_config: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Files {
    pub enabled: bool,
    pub files: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Telegram {
    pub enabled: bool,
    /// Flatpak app id (empty = native client).
    pub flatpak_id: String,
    /// Native command, used when flatpak_id is empty.
    pub command: String,
    /// Try to hand the theme file to the client (does not work with AyuGram/Telegram flatpaks).
    pub open_after_apply: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Nvim {
    pub enabled: bool,
    pub files: Vec<String>,
    /// Re-run these plugin specs' `config()` in running instances.
    pub reload_modules: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Kitty {
    pub enabled: bool,
    pub file: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            baseline_palette: "original".into(),
            gtk: Gtk::default(),
            kvantum: Kvantum::default(),
            flatpak: Flatpak::default(),
            steam: Files::default(),
            telegram: Telegram::default(),
            discord: Files::default(),
            nvim: Nvim::default(),
            kitty: Kitty::default(),
        }
    }
}

impl Default for Gtk {
    fn default() -> Self {
        Gtk {
            enabled: true,
            source_theme: "Graphite-pink-Dark".into(),
            output_name: "ThemeChanger".into(),
            recolor_png_assets: true,
            adwaita: true,
            gtk4_user_css: true,
        }
    }
}

impl Default for Kvantum {
    fn default() -> Self {
        Kvantum {
            enabled: true,
            source_theme: "Pink-Nord".into(),
            output_name: "ThemeChanger".into(),
            match_gtk: true,
            qtct_color_files: vec![],
        }
    }
}

impl Default for Telegram {
    fn default() -> Self {
        Telegram { enabled: true, flatpak_id: String::new(), command: "telegram-desktop".into(), open_after_apply: false }
    }
}

impl Default for Nvim {
    fn default() -> Self {
        Nvim { enabled: true, files: vec![], reload_modules: vec![] }
    }
}

impl Default for Kitty {
    fn default() -> Self {
        Kitty { enabled: true, file: "~/.config/kitty/colors-kitty.conf".into() }
    }
}

pub fn config_path() -> PathBuf {
    crate::paths::config_dir().join("config.toml")
}

impl Config {
    pub fn load() -> Result<Config> {
        let p = config_path();
        let s = std::fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
        toml::from_str(&s).with_context(|| format!("parsing {}", p.display()))
    }

    pub fn load_or_detect() -> Result<Config> {
        if config_path().exists() {
            return Config::load();
        }
        let c = Config::detect(None);
        c.save()?;
        Ok(c)
    }

    pub fn save(&self) -> Result<()> {
        crate::util::write_atomic(&config_path(), toml::to_string_pretty(self)?.as_bytes())?;
        Ok(())
    }

    /// Inspect the running system to fill in what is themed and where. Preferences and, once the
    /// generated themes are active, the source theme names are carried over from `previous`.
    pub fn detect(previous: Option<&Config>) -> Config {
        let mut c = previous.cloned().unwrap_or_default();
        c.kvantum.qtct_color_files.clear();
        c.steam.files.clear();
        c.telegram.flatpak_id.clear();
        c.discord.files.clear();
        c.nvim.files.clear();
        c.nvim.reload_modules.clear();
        let cfg = xdg_config();
        let home = home();

        // GTK: currently applied theme
        let current = crate::util::run("gsettings", &["get", "org.gnome.desktop.interface", "gtk-theme"])
            .map(|s| s.trim().trim_matches('\'').to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| Ini::load(&cfg.join("gtk-3.0/settings.ini")).get("Settings", "gtk-theme-name"));
        if let Some(t) = current
            && t != c.gtk.output_name
            && find_gtk_theme(&t).is_some()
        {
            c.gtk.source_theme = t;
        }
        c.gtk.enabled = find_gtk_theme(&c.gtk.source_theme).is_some();

        // Kvantum
        if let Some(t) = Ini::load(&cfg.join("Kvantum/kvantum.kvconfig")).get("General", "theme")
            && t != c.kvantum.output_name
        {
            c.kvantum.source_theme = t;
        }
        c.kvantum.enabled = cfg.join("Kvantum").join(&c.kvantum.source_theme).is_dir();
        for qt in ["qt5ct", "qt6ct"] {
            let ini = Ini::load(&cfg.join(qt).join(format!("{qt}.conf")));
            if ini.get("Appearance", "custom_palette").as_deref() == Some("true")
                && let Some(p) = ini.get("Appearance", "color_scheme_path")
                && expand(&p).is_file()
            {
                c.kvantum.qtct_color_files.push(tilde(&expand(&p)));
            }
        }

        c.flatpak.enabled = crate::util::which("flatpak");

        // Steam / Adwaita-for-Steam
        for p in [
            xdg_data().join("Steam/steamui/adwaita/custom.css"),
            home.join(".steam/steam/steamui/adwaita/custom.css"),
            home.join(".scripts/Adwaita-for-Steam/custom/custom.css"),
        ] {
            if p.is_file() {
                let real = std::fs::canonicalize(&p).unwrap_or(p.clone());
                let t = tilde(&real);
                if !c.steam.files.contains(&t) {
                    c.steam.files.push(t);
                }
            }
        }
        c.steam.enabled = !c.steam.files.is_empty();

        // Telegram
        let flatpaks = ["com.ayugram.desktop", "org.telegram.desktop", "io.github.kotatogram"];
        let installed =
            |id: &str| xdg_data().join("flatpak/app").join(id).exists() || PathBuf::from("/var/lib/flatpak/app").join(id).exists();
        let running_flatpak = crate::util::processes()
            .iter()
            .any(|(_, comm, argv)| comm == "bwrap" && argv.iter().any(|a| a.contains("ayugram") || a.contains("telegram")));
        let native = ["ayugram-desktop", "telegram-desktop", "kotatogram-desktop"].into_iter().find(|b| crate::util::which(b));
        if let Some(id) = flatpaks.iter().find(|id| installed(id)).filter(|_| running_flatpak || native.is_none()) {
            c.telegram.flatpak_id = id.to_string();
        } else if let Some(b) = native {
            c.telegram.command = b.to_string();
        }
        c.telegram.enabled = !c.telegram.flatpak_id.is_empty() || native.is_some();

        // Discord: Vesktop / Vencord / BetterDiscord enabled themes
        for dir in ["vesktop", "Vencord", "BetterDiscord"] {
            let base = cfg.join(dir);
            let settings = base.join("settings/settings.json");
            let enabled: Vec<String> = std::fs::read_to_string(&settings)
                .ok()
                .and_then(|s| {
                    let i = s.find("\"enabledThemes\"")?;
                    let rest = &s[i..];
                    let a = rest.find('[')?;
                    let b = rest.find(']')?;
                    Some(rest[a + 1..b].split(',').map(|x| x.trim().trim_matches('"').to_string()).filter(|x| !x.is_empty()).collect())
                })
                .unwrap_or_default();
            for t in enabled {
                let p = base.join("themes").join(&t);
                if p.is_file() {
                    c.discord.files.push(tilde(&p));
                }
            }
            if dir == "BetterDiscord"
                && let Ok(rd) = std::fs::read_dir(base.join("themes"))
            {
                for e in rd.flatten() {
                    if e.path().extension().is_some_and(|x| x == "css") {
                        c.discord.files.push(tilde(&e.path()));
                    }
                }
            }
        }
        c.discord.enabled = !c.discord.files.is_empty();

        // Neovim: Lua plugin specs containing hex colors
        let nv = cfg.join("nvim");
        for f in ["lua/plugins/colorscheme.lua", "lua/plugins/lualine.lua", "lua/plugins/theme.lua", "lua/colors.lua"] {
            let p = nv.join(f);
            if p.is_file() {
                c.nvim.files.push(tilde(&p));
                if f.starts_with("lua/plugins/") {
                    c.nvim.reload_modules.push(f.trim_start_matches("lua/").trim_end_matches(".lua").to_string());
                }
            }
        }
        c.nvim.enabled = !c.nvim.files.is_empty();

        // Kitty
        let kconf = cfg.join("kitty/kitty.conf");
        let ktext = std::fs::read_to_string(&kconf).unwrap_or_default();
        let include = ktext
            .lines()
            .filter_map(|l| l.trim().strip_prefix("include "))
            .map(|s| s.trim().to_string())
            .find(|s| s.contains("color") || s.contains("theme"));
        c.kitty.file = match include {
            Some(f) => tilde(&cfg.join("kitty").join(expand(&f))),
            None => "~/.config/kitty/colors-kitty.conf".into(),
        };
        c.kitty.enabled = kconf.exists();
        c
    }
}

/// Locate a GTK theme directory by name.
pub fn find_gtk_theme(name: &str) -> Option<PathBuf> {
    [xdg_data().join("themes"), home().join(".themes"), PathBuf::from("/usr/share/themes")]
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.join("gtk-3.0").is_dir() || p.join("gtk-4.0").is_dir())
}

pub fn tilde(p: &std::path::Path) -> String {
    match p.strip_prefix(home()) {
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}
