//! The palette model: semantic roles + 16 terminal colors, TOML (de)serialization.

use crate::color::Rgb;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

macro_rules! roles {
    ($($variant:ident => $name:literal, $anchor:literal, $desc:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Role { $($variant),* }

        impl Role {
            pub const ALL: &'static [Role] = &[$(Role::$variant),*];
            pub fn name(self) -> &'static str { match self { $(Role::$variant => $name),* } }
            /// Whether colors in existing themes are matched against this role.
            pub fn is_anchor(self) -> bool { match self { $(Role::$variant => $anchor),* } }
            pub fn description(self) -> &'static str { match self { $(Role::$variant => $desc),* } }
            pub fn from_name(s: &str) -> Option<Role> {
                let s = s.replace('-', "_");
                match s.as_str() { $($name => Some(Role::$variant),)* _ => None }
            }
        }
    };
}

roles! {
    Bg => "bg", true, "Main window / terminal background";
    BgDim => "bg_dim", true, "Darkest background (floats, shadows)";
    Surface => "surface", true, "Sidebars, cards, popovers";
    SurfaceHigh => "surface_high", true, "Raised surfaces, hover";
    SurfaceHighest => "surface_highest", true, "Highest surfaces, borders";
    Fg => "fg", true, "Main text color";
    FgBright => "fg_bright", true, "Bright / emphasized text";
    FgMuted => "fg_muted", true, "Dimmed text, placeholders";
    Accent => "accent", true, "Main accent (selection, buttons)";
    AccentBright => "accent_bright", true, "Vivid accent (focus, active)";
    AccentDim => "accent_dim", true, "Dark accent container / borders";
    AccentFg => "accent_fg", false, "Text on top of accent";
    Secondary => "secondary", true, "Secondary accent";
    Tertiary => "tertiary", true, "Tertiary accent";
    Error => "error", true, "Errors / destructive";
    Warning => "warning", true, "Warnings";
    Success => "success", true, "Success";
    Info => "info", true, "Information / links";
}

pub const ROLE_COUNT: usize = Role::ALL.len();

pub const ANSI_NAMES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright black",
    "bright red",
    "bright green",
    "bright yellow",
    "bright blue",
    "bright magenta",
    "bright cyan",
    "bright white",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub dark: bool,
    pub roles: [Rgb; ROLE_COUNT],
    pub ansi: [Rgb; 16],
    /// Generation parameters (if generated with monet), so the TUI can reload them.
    pub generator: Option<crate::monet::MonetOptions>,
}

impl std::ops::Index<Role> for Palette {
    type Output = Rgb;
    fn index(&self, r: Role) -> &Rgb {
        &self.roles[r as usize]
    }
}

impl std::ops::IndexMut<Role> for Palette {
    fn index_mut(&mut self, r: Role) -> &mut Rgb {
        &mut self.roles[r as usize]
    }
}

fn h(s: &str) -> Rgb {
    Rgb::parse(s).expect("valid builtin color")
}

impl Palette {
    /// Your hand-made pink system palette, as found on the system on first run.
    /// It is the anchor set used to recolor the backed-up themes.
    pub fn original_pink() -> Palette {
        use Role::*;
        let mut p = Palette {
            name: "original".into(),
            dark: true,
            roles: [Rgb::BLACK; ROLE_COUNT],
            ansi: [
                "#20000f", "#ff595f", "#8eff69", "#ffdd59", "#f2477a", "#760023", "#ff0055", "#ffedf2", "#a5979b", "#ffffff", "#b0ff96",
                "#ffe996", "#ff7fa5", "#ff96b5", "#ffbbcf", "#fff7f9",
            ]
            .map(h),
            generator: None,
        };
        for (r, c) in [
            (Bg, "#21000f"),
            (BgDim, "#0b000d"),
            (Surface, "#330916"),
            (SurfaceHigh, "#44091a"),
            (SurfaceHighest, "#541d34"),
            (Fg, "#ff6996"),
            (FgBright, "#ffedf2"),
            (FgMuted, "#a5979b"),
            (Accent, "#f06292"),
            (AccentBright, "#ff0042"),
            (AccentDim, "#760023"),
            (AccentFg, "#21000f"),
            (Secondary, "#ce93d8"),
            (Tertiary, "#420069"),
            (Error, "#ff595f"),
            (Warning, "#fdd633"),
            (Success, "#81c995"),
            (Info, "#2196f3"),
        ] {
            p[r] = h(c);
        }
        p
    }

    pub fn same_colors(&self, other: &Palette) -> bool {
        self.roles == other.roles && self.ansi == other.ansi
    }

    pub fn set(&mut self, key: &str, c: Rgb) -> Result<()> {
        if let Some(r) = Role::from_name(key) {
            self[r] = c;
        } else if let Some(i) = parse_ansi_key(key) {
            self.ansi[i] = c;
        } else {
            bail!("unknown color key '{key}' (roles: {}, or color0..color15)", role_names().join(", "));
        }
        Ok(())
    }

    /// All editable entries as (key, color).
    pub fn entries(&self) -> Vec<(String, Rgb)> {
        let mut v: Vec<(String, Rgb)> = Role::ALL.iter().map(|r| (r.name().to_string(), self[*r])).collect();
        v.extend((0..16).map(|i| (format!("color{i}"), self.ansi[i])));
        v
    }

    pub fn to_toml(&self) -> Result<String> {
        let f = PaletteFile {
            name: self.name.clone(),
            dark: self.dark,
            colors: Role::ALL.iter().map(|r| (r.name().to_string(), self[*r].hex())).collect(),
            ansi: self.ansi.iter().map(|c| c.hex()).collect(),
            generator: self.generator.clone(),
        };
        Ok(toml::to_string_pretty(&f)?)
    }

    pub fn from_toml(s: &str) -> Result<Palette> {
        let f: PaletteFile = toml::from_str(s)?;
        let mut p = Palette::original_pink();
        p.name = f.name;
        p.dark = f.dark;
        p.generator = f.generator;
        for (k, v) in &f.colors {
            let role = Role::from_name(k).ok_or_else(|| anyhow!("unknown role '{k}'"))?;
            p[role] = Rgb::parse(v).ok_or_else(|| anyhow!("bad color for {k}: {v}"))?;
        }
        if f.ansi.len() == 16 {
            for (i, v) in f.ansi.iter().enumerate() {
                p.ansi[i] = Rgb::parse(v).ok_or_else(|| anyhow!("bad ansi color {v}"))?;
            }
        } else if !f.ansi.is_empty() {
            bail!("ansi must contain exactly 16 colors");
        }
        Ok(p)
    }

    pub fn load(path: &Path) -> Result<Palette> {
        let s = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Palette::from_toml(&s).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        crate::util::write_atomic(path, self.to_toml()?.as_bytes())?;
        Ok(())
    }
}

fn parse_ansi_key(key: &str) -> Option<usize> {
    let n = key.strip_prefix("color").or_else(|| key.strip_prefix("ansi"))?;
    let i: usize = n.parse().ok()?;
    (i < 16).then_some(i)
}

pub fn role_names() -> Vec<&'static str> {
    Role::ALL.iter().map(|r| r.name()).collect()
}

#[derive(Serialize, Deserialize)]
struct PaletteFile {
    name: String,
    #[serde(default = "yes")]
    dark: bool,
    #[serde(default)]
    colors: BTreeMap<String, String>,
    #[serde(default)]
    ansi: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generator: Option<crate::monet::MonetOptions>,
}

fn yes() -> bool {
    true
}

// ---------- palette store ----------

pub fn palettes_dir() -> PathBuf {
    crate::paths::config_dir().join("palettes")
}

pub fn palette_path(name: &str) -> PathBuf {
    palettes_dir().join(format!("{name}.toml"))
}

/// The last applied palette.
pub fn current_path() -> PathBuf {
    crate::paths::config_dir().join("current.toml")
}

/// Reject names that would escape the palette directory or shadow a built-in palette.
pub fn validate_name(name: &str) -> Result<()> {
    if matches!(name, "original" | "current") {
        bail!("'{name}' is reserved; choose another palette name");
    }
    if name.trim().is_empty() || name.starts_with('.') || name.contains(['/', '\0']) {
        bail!("invalid palette name '{name}'");
    }
    Ok(())
}

pub fn list_palettes() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(palettes_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? == "toml" { Some(p.file_stem()?.to_string_lossy().into_owned()) } else { None }
        })
        .collect();
    v.sort();
    v
}

/// Resolve a palette argument: a saved name, a path to a .toml, or "original"/"current".
pub fn resolve(arg: &str) -> Result<Palette> {
    let p = Path::new(arg);
    if arg.ends_with(".toml") && p.exists() {
        return Palette::load(p);
    }
    let path = palette_path(arg);
    if path.exists() {
        return Palette::load(&path);
    }
    match arg {
        "original" => return Ok(Palette::original_pink()),
        "current" if current_path().exists() => return Palette::load(&current_path()),
        _ => {}
    }
    bail!("no palette named '{arg}' (saved: {})", list_palettes().join(", "))
}

/// The palette used as anchor set for recoloring the baseline themes.
pub fn baseline() -> Palette {
    resolve("original").unwrap_or_else(|_| Palette::original_pink())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toml_roundtrip() {
        let p = Palette::original_pink();
        let q = Palette::from_toml(&p.to_toml().unwrap()).unwrap();
        assert_eq!(p, q);
    }

    #[test]
    fn names() {
        for ok in ["pink01", "my theme", "a.b"] {
            assert!(validate_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", " ", "original", "current", "../x", "a/b", ".hidden"] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
    }
}
