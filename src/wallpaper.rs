//! Find the current wallpaper (swaybg, swww/awww, hyprpaper, wpaperd, mpvpaper).

use crate::paths::{expand, xdg_config};
use std::path::PathBuf;

const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "webp"];

fn is_image(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| IMAGE_EXT.contains(&e.to_string_lossy().to_lowercase().as_str())) && p.is_file()
}

/// Candidate wallpapers, best first.
pub fn detect() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for (_, comm, argv) in crate::util::processes() {
        match comm.as_str() {
            "swaybg" => {
                let mut it = argv.iter();
                while let Some(a) = it.next() {
                    if a == "-i" || a == "--image" {
                        if let Some(p) = it.next() {
                            out.push(expand(p));
                        }
                    } else if let Some(p) = a.strip_prefix("--image=") {
                        out.push(expand(p));
                    }
                }
            }
            "mpvpaper" => {
                if let Some(p) = argv.last() {
                    out.push(expand(p));
                }
            }
            "swww-daemon" | "awww-daemon" => {
                let bin = comm.trim_end_matches("-daemon");
                if let Some(s) = crate::util::run(bin, &["query"]) {
                    for l in s.lines() {
                        if let Some(i) = l.find("image: ") {
                            out.push(PathBuf::from(l[i + 7..].trim()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // hyprpaper config
    if let Ok(s) = std::fs::read_to_string(xdg_config().join("hypr/hyprpaper.conf")) {
        for l in s.lines() {
            let l = l.trim();
            if let Some(v) = l.strip_prefix("path").map(|r| r.trim_start()).and_then(|r| r.strip_prefix('=')) {
                out.push(expand(v.trim()));
            } else if let Some(v) = l.strip_prefix("wallpaper").map(|r| r.trim_start()).and_then(|r| r.strip_prefix('=')) {
                if let Some((_, p)) = v.split_once(',') {
                    out.push(expand(p.trim()));
                }
            }
        }
    }
    // wpaperd
    if let Ok(s) = std::fs::read_to_string(xdg_config().join("wpaperd/config.toml")) {
        for l in s.lines() {
            if let Some(v) = l.trim().strip_prefix("path").and_then(|r| r.trim_start().strip_prefix('=')) {
                out.push(expand(v.trim().trim_matches('"')));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| is_image(p) && seen.insert(p.clone()));
    out
}
