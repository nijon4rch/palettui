//! GTK 2/3/4 + libadwaita: recolor the baseline copy of the source theme into a new theme.

use super::Ctx;
use crate::color::Rgb;
use crate::config::{Config, find_gtk_theme};
use crate::palette::{Palette, Role};
use crate::paths::{home, xdg_config, xdg_data};
use crate::recolor::{Syntax, recolor, recolor_png};
use crate::util::{Ini, copy_tree, remove_any, run, walk, write_atomic};
use anyhow::{Context, Result};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

pub fn backup_paths(cfg: &Config) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [xdg_data().join("themes"), home().join(".themes")]
        .into_iter()
        .map(|d| d.join(&cfg.gtk.source_theme))
        .filter(|p| p.exists())
        .collect();
    if v.is_empty()
        && let Some(p) = find_gtk_theme(&cfg.gtk.source_theme)
    {
        v.push(p);
    }
    let c = xdg_config();
    v.extend([
        c.join("gtk-3.0/settings.ini"),
        c.join("gtk-3.0/gtk.css"),
        c.join("gtk-4.0"),
        home().join(".gtkrc-2.0"),
        c.join("xsettingsd"),
    ]);
    v
}

enum Out {
    Data(Vec<u8>),
    Link(PathBuf),
}

pub fn apply(ctx: &Ctx) -> Result<String> {
    let cfg = &ctx.cfg.gtk;
    let live_src = find_gtk_theme(&cfg.source_theme).with_context(|| format!("GTK theme '{}' not found", cfg.source_theme))?;
    let src = ctx.source(&live_src)?;
    let p = ctx.dst;

    let files = walk(&src);
    let outputs: Vec<(PathBuf, Out)> = files
        .par_iter()
        .map(|rel| -> Result<(PathBuf, Out)> {
            let path = src.join(rel);
            let meta = std::fs::symlink_metadata(&path)?;
            if meta.file_type().is_symlink() {
                return Ok((rel.clone(), Out::Link(std::fs::read_link(&path)?)));
            }
            let data = std::fs::read(&path)?;
            let name = rel.file_name().unwrap_or_default().to_string_lossy();
            let ext = rel.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let text = |syn: Syntax| -> Vec<u8> {
                match std::str::from_utf8(&data) {
                    Ok(s) => recolor(s, syn, &ctx.map).0.into_bytes(),
                    Err(_) => data.clone(),
                }
            };
            let out = match ext.as_str() {
                "css" => {
                    let mut v = text(Syntax::Css);
                    if cfg.adwaita && rel.starts_with("gtk-4.0") {
                        v.extend_from_slice(adwaita_css(p).as_bytes());
                    }
                    v
                }
                "rc" | "gtkrc" => text(Syntax::Generic),
                _ if name == "gtkrc" => text(Syntax::Generic),
                "svg" => text(Syntax::Xml),
                "png" if cfg.recolor_png_assets => recolor_png(&data, &ctx.map).unwrap_or(data),
                "theme" if name == "index.theme" => {
                    let s = String::from_utf8_lossy(&data);
                    s.lines()
                        .map(|l| match l.split_once('=') {
                            Some((k, _)) if matches!(k, "Name" | "GtkTheme" | "MetacityTheme") => {
                                format!("{k}={}", cfg.output_name)
                            }
                            _ => l.to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        .into_bytes()
                }
                _ => data,
            };
            Ok((rel.clone(), Out::Data(out)))
        })
        .collect::<Result<_>>()?;

    // write the theme to every user theme dir (~/.themes is what flatpaks can see)
    let mut dests = vec![xdg_data().join("themes").join(&cfg.output_name)];
    let dot = home().join(".themes");
    if dot.is_dir() || ctx.cfg.flatpak.enabled {
        dests.push(dot.join(&cfg.output_name));
    }
    dests.par_iter().try_for_each(|d| write_theme(d, &outputs))?;

    // ~/.config/gtk-4.0: real files (symlinks would dangle inside flatpak sandboxes)
    if cfg.gtk4_user_css {
        let theme4 = dests[0].join("gtk-4.0");
        let user4 = xdg_config().join("gtk-4.0");
        for f in ["gtk.css", "gtk-dark.css"] {
            let s = theme4.join(f);
            if s.exists() {
                write_atomic(&user4.join(f), &std::fs::read(&s)?)?;
            }
        }
        if theme4.join("assets").is_dir() {
            let tmp = user4.join(".assets.tc-new");
            remove_any(&tmp)?;
            copy_tree(&theme4.join("assets"), &tmp)?;
            remove_any(&user4.join("assets"))?;
            std::fs::rename(&tmp, user4.join("assets"))?;
        }
    }

    set_theme_settings(&cfg.output_name, p.dark)?;
    reload_running(Some(&cfg.output_name));
    if let Some(a) = accent_name(p[Role::Accent]) {
        run("gsettings", &["set", "org.gnome.desktop.interface", "accent-color", a]);
    }
    Ok(format!("{} files → {}", outputs.len(), dests.iter().map(|d| crate::config::tilde(d)).collect::<Vec<_>>().join(", ")))
}

fn write_theme(dest: &Path, outputs: &[(PathBuf, Out)]) -> Result<()> {
    let tmp = dest.with_file_name(format!(".{}.tc-new", dest.file_name().unwrap().to_string_lossy()));
    remove_any(&tmp)?;
    for (rel, o) in outputs {
        let p = tmp.join(rel);
        std::fs::create_dir_all(p.parent().unwrap())?;
        match o {
            Out::Data(d) => std::fs::write(&p, d)?,
            Out::Link(t) => std::os::unix::fs::symlink(t, &p)?,
        }
    }
    remove_any(dest)?;
    std::fs::rename(&tmp, dest).with_context(|| format!("installing {}", dest.display()))?;
    Ok(())
}

fn set_theme_settings(name: &str, dark: bool) -> Result<()> {
    let c = xdg_config();
    for f in ["gtk-3.0/settings.ini", "gtk-4.0/settings.ini"] {
        let path = c.join(f);
        if !path.exists() && f.starts_with("gtk-4.0") {
            continue;
        }
        let mut ini = Ini::load(&path);
        ini.set("Settings", "gtk-theme-name", name);
        ini.set("Settings", "gtk-application-prefer-dark-theme", if dark { "1" } else { "0" });
        write_atomic(&path, ini.to_string().as_bytes())?;
    }
    let rc2 = home().join(".gtkrc-2.0");
    if let Ok(s) = std::fs::read_to_string(&rc2) {
        let s: Vec<String> = s
            .lines()
            .map(|l| if l.trim_start().starts_with("gtk-theme-name") { format!("gtk-theme-name=\"{name}\"") } else { l.into() })
            .collect();
        write_atomic(&rc2, (s.join("\n") + "\n").as_bytes())?;
    }
    let xs = c.join("xsettingsd/xsettingsd.conf");
    if let Ok(s) = std::fs::read_to_string(&xs) {
        let s: Vec<String> = s
            .lines()
            .map(|l| if l.trim_start().starts_with("Net/ThemeName") { format!("Net/ThemeName \"{name}\"") } else { l.into() })
            .collect();
        write_atomic(&xs, (s.join("\n") + "\n").as_bytes())?;
    }
    run("gsettings", &["set", "org.gnome.desktop.interface", "color-scheme", if dark { "prefer-dark" } else { "prefer-light" }]);
    Ok(())
}

/// Make running GTK apps re-read the theme: briefly switch the theme name and back.
pub fn reload_running(name: Option<&str>) {
    let name = match name {
        Some(n) => n.to_string(),
        None => match run("gsettings", &["get", "org.gnome.desktop.interface", "gtk-theme"]) {
            Some(s) => s.trim().trim_matches('\'').to_string(),
            None => return,
        },
    };
    let key = ["set", "org.gnome.desktop.interface", "gtk-theme"];
    run("gsettings", &[key[0], key[1], key[2], "Adwaita"]);
    std::thread::sleep(std::time::Duration::from_millis(60));
    run("gsettings", &[key[0], key[1], key[2], &name]);
    for (pid, comm, _) in crate::util::processes() {
        if comm == "xsettingsd" {
            crate::util::signal(pid, "HUP");
        }
    }
}

/// Closest GNOME accent-color enum value.
fn accent_name(c: Rgb) -> Option<&'static str> {
    let l = c.oklch();
    if l.c < 0.04 {
        return Some("slate");
    }
    let table = [
        (29.0, "red"),
        (55.0, "orange"),
        (95.0, "yellow"),
        (145.0, "green"),
        (190.0, "teal"),
        (255.0, "blue"),
        (305.0, "purple"),
        (350.0, "pink"),
    ];
    table
        .iter()
        .min_by(|a, b| {
            crate::color::hue_diff(a.0, l.h).abs().partial_cmp(&crate::color::hue_diff(b.0, l.h).abs()).unwrap()
        })
        .map(|x| x.1)
}

fn rgba(c: Rgb, a: f32) -> String {
    format!("rgba({}, {}, {}, {a})", c.r, c.g, c.b)
}

/// libadwaita named colors (GTK ≤ 4.14 style) and CSS variables (libadwaita ≥ 1.6).
pub fn adwaita_css(p: &Palette) -> String {
    use Role::*;
    let shade = rgba(Rgb::BLACK, if p.dark { 0.36 } else { 0.07 });
    let pairs: Vec<(&str, String)> = vec![
        ("accent_color", p[Accent].hex()),
        ("accent_bg_color", p[Accent].hex()),
        ("accent_fg_color", p[AccentFg].hex()),
        ("destructive_color", p[Error].hex()),
        ("destructive_bg_color", p[Error].hex()),
        ("destructive_fg_color", p[Bg].hex()),
        ("success_color", p[Success].hex()),
        ("success_bg_color", p[Success].hex()),
        ("success_fg_color", p[Bg].hex()),
        ("warning_color", p[Warning].hex()),
        ("warning_bg_color", p[Warning].hex()),
        ("warning_fg_color", rgba(Rgb::BLACK, 0.8)),
        ("error_color", p[Error].hex()),
        ("error_bg_color", p[Error].hex()),
        ("error_fg_color", p[Bg].hex()),
        ("window_bg_color", p[Bg].hex()),
        ("window_fg_color", p[Fg].hex()),
        ("view_bg_color", p[Bg].hex()),
        ("view_fg_color", p[Fg].hex()),
        ("headerbar_bg_color", p[Bg].hex()),
        ("headerbar_fg_color", p[Fg].hex()),
        ("headerbar_border_color", p[Fg].hex()),
        ("headerbar_backdrop_color", p[Bg].hex()),
        ("headerbar_shade_color", shade.clone()),
        ("headerbar_darker_shade_color", shade.clone()),
        ("sidebar_bg_color", p[Surface].hex()),
        ("sidebar_fg_color", p[Fg].hex()),
        ("sidebar_backdrop_color", p[Bg].hex()),
        ("sidebar_shade_color", shade.clone()),
        ("sidebar_border_color", p[SurfaceHighest].hex()),
        ("secondary_sidebar_bg_color", p[Surface].hex()),
        ("secondary_sidebar_fg_color", p[Fg].hex()),
        ("secondary_sidebar_backdrop_color", p[Bg].hex()),
        ("secondary_sidebar_shade_color", shade.clone()),
        ("secondary_sidebar_border_color", p[SurfaceHighest].hex()),
        ("card_bg_color", p[Surface].hex()),
        ("card_fg_color", p[Fg].hex()),
        ("card_shade_color", shade.clone()),
        ("dialog_bg_color", p[Surface].hex()),
        ("dialog_fg_color", p[Fg].hex()),
        ("popover_bg_color", p[Surface].hex()),
        ("popover_fg_color", p[Fg].hex()),
        ("popover_shade_color", shade.clone()),
        ("thumbnail_bg_color", p[Surface].hex()),
        ("thumbnail_fg_color", p[Fg].hex()),
        ("shade_color", shade.clone()),
        ("scrollbar_outline_color", rgba(Rgb::BLACK, 0.5)),
    ];
    let mut s = String::from("\n\n/* ---- themechanger: libadwaita colors ---- */\n");
    for (k, v) in &pairs {
        s.push_str(&format!("@define-color {k} {v};\n"));
    }
    s.push_str(":root {\n");
    for (k, v) in &pairs {
        let var = k.trim_end_matches("_color").replace('_', "-");
        s.push_str(&format!("  --{var}-color: {v};\n"));
    }
    s.push_str("}\n");
    s
}
