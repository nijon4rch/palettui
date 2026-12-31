//! Kvantum (+ qt5ct/qt6ct custom palettes).

use super::Ctx;
use crate::color::Rgb;
use crate::config::Config;
use crate::palette::{Palette, Role};
use crate::paths::{expand, xdg_config};
use crate::recolor::{Syntax, recolor};
use crate::util::{Ini, write_atomic};
use anyhow::{Context, Result};
use std::path::PathBuf;

pub fn backup_paths(cfg: &Config) -> Vec<PathBuf> {
    let c = xdg_config();
    let mut v = vec![c.join("Kvantum")];
    for qt in ["qt5ct", "qt6ct"] {
        v.push(c.join(qt));
    }
    v.extend(cfg.kvantum.qtct_color_files.iter().map(|f| expand(f)));
    v
}

pub fn apply(ctx: &Ctx) -> Result<String> {
    let k = &ctx.cfg.kvantum;
    let p = ctx.dst;
    let kv = xdg_config().join("Kvantum");
    let src_dir = ctx.source(&kv.join(&k.source_theme))?;
    let out_dir = kv.join(&k.output_name);

    let conf_src = src_dir.join(format!("{}.kvconfig", k.source_theme));
    let svg_src = src_dir.join(format!("{}.svg", k.source_theme));
    let conf = std::fs::read_to_string(&conf_src).with_context(|| format!("reading {}", conf_src.display()))?;
    let svg = std::fs::read_to_string(&svg_src).with_context(|| format!("reading {}", svg_src.display()))?;

    let ((svg_out, n_svg), (mut conf_out, n_conf)) =
        rayon::join(|| recolor(&svg, Syntax::Xml, &ctx.map), || recolor(&conf, Syntax::Generic, &ctx.map));
    if k.match_gtk {
        conf_out = match_gtk(&conf_out, p);
    }
    write_atomic(&out_dir.join(format!("{}.kvconfig", k.output_name)), conf_out.as_bytes())?;
    write_atomic(&out_dir.join(format!("{}.svg", k.output_name)), svg_out.as_bytes())?;

    // select it
    let sel = kv.join("kvantum.kvconfig");
    let mut ini = Ini::load(&sel);
    ini.set("General", "theme", &k.output_name);
    write_atomic(&sel, ini.to_string().as_bytes())?;

    // qt5ct / qt6ct custom palette
    for f in &k.qtct_color_files {
        let live = expand(f);
        let out = if k.match_gtk {
            qtct_scheme(p)
        } else {
            let src = ctx.source(&live)?;
            recolor(&std::fs::read_to_string(src)?, Syntax::QtArgb, &ctx.map).0
        };
        write_atomic(&live, out.as_bytes())?;
    }
    Ok(format!("{} colors in kvconfig, {} in svg → {}", n_conf, n_svg, crate::config::tilde(&out_dir)))
}

/// Align Kvantum's palette with the GTK theme: themed text instead of the theme's own whites.
fn match_gtk(conf: &str, p: &Palette) -> String {
    use Role::*;
    let general = |key: &str| -> Option<Rgb> {
        Some(match key {
            "window.color" | "base.color" => p[Bg],
            "alt.base.color" | "mid.color" => p[Surface],
            "dark.color" => p[BgDim],
            "button.color" => p[SurfaceHigh],
            "light.color" | "mid.light.color" => p[SurfaceHighest],
            "highlight.color" => p[Accent],
            "inactive.highlight.color" => p[AccentDim],
            "text.color" | "window.text.color" | "button.text.color" | "tooltip.text.color" | "progress.indicator.text.color" => p[Fg],
            "highlight.text.color" => p[AccentFg],
            "disabled.text.color" => p[FgMuted],
            "link.color" => p[AccentBright],
            "link.visited.color" => p[Secondary],
            _ => return None,
        })
    };
    let mut section = String::new();
    conf.lines()
        .map(|l| {
            let t = l.trim();
            if t.starts_with('[') {
                section = t.to_string();
                return l.to_string();
            }
            let Some((k, _)) = t.split_once('=') else { return l.to_string() };
            let k = k.trim();
            let c = if section == "[GeneralColors]" {
                general(k)
            } else {
                match k {
                    "text.normal.color" | "text.focus.color" => Some(p[Fg]),
                    "text.press.color" | "text.toggle.color" => Some(p[FgBright]),
                    _ => None,
                }
            };
            match c {
                Some(c) => format!("{k}={}", c.hex()),
                None => l.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// qt5ct/qt6ct color scheme (QPalette role order, #AARRGGBB).
pub fn qtct_scheme(p: &Palette) -> String {
    use Role::*;
    let a = |c: Rgb, alpha: u8| format!("#{alpha:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    let row = |text: Rgb, disabled: bool| -> String {
        let t = if disabled { p[FgMuted] } else { text };
        [
            a(t, 0xff),                                               // WindowText
            a(p[SurfaceHigh], 0xff),                                  // Button
            a(p[SurfaceHighest], 0xff),                               // Light
            a(p[SurfaceHigh], 0xff),                                  // Midlight
            a(p[BgDim], 0xff),                                        // Dark
            a(p[Surface], 0xff),                                      // Mid
            a(t, 0xff),                                               // Text
            a(p[FgBright], 0xff),                                     // BrightText
            a(t, 0xff),                                               // ButtonText
            a(p[Bg], 0xff),                                           // Base
            a(p[Bg], 0xff),                                           // Window
            a(Rgb::BLACK, 0xff),                                      // Shadow
            a(if disabled { p[AccentDim] } else { p[Accent] }, 0xff), // Highlight
            a(p[AccentFg], 0xff),                                     // HighlightedText
            a(p[AccentBright], 0xff),                                 // Link
            a(p[Secondary], 0xff),                                    // LinkVisited
            a(p[Surface], 0xff),                                      // AlternateBase
            a(p[Bg], 0xff),                                           // NoRole
            a(p[Surface], 0xff),                                      // ToolTipBase
            a(p[Fg], 0xff),                                           // ToolTipText
            a(p[FgMuted], 0x80),                                      // PlaceholderText
            a(p[Accent], 0xff),                                       // Accent
        ]
        .join(", ")
    };
    format!(
        "[ColorScheme]\nactive_colors={}\ndisabled_colors={}\ninactive_colors={}\n",
        row(p[Fg], false),
        row(p[Fg], true),
        row(p[Fg], false)
    )
}
