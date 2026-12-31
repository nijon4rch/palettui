//! End-to-end tests of the real binary in a throwaway home directory.
//!
//! `PATH` points to an empty directory, so no `gsettings`, `kill`, `nvim` or `flatpak` can reach
//! the desktop session the tests run in.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

const GTK_CSS: &str = "window { color: #ff6996; background: #21000f; }\n";
const KITTY: &str = "foreground #ff6996\nbackground #21000f\n";
const NVIM: &str = "return { fg = \"#ff6996\", bg = \"#21000f\" }\n";

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Home {
    /// A home with a GTK theme, a kitty color file and a Neovim plugin spec.
    fn new() -> Home {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let h = Home(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("home-{}-{n}", std::process::id())));
        fs::create_dir_all(h.path("empty-path")).unwrap();
        h.write(".local/share/themes/Pinky/gtk-3.0/gtk.css", GTK_CSS);
        h.write(".local/share/themes/Pinky/gtk-4.0/gtk.css", GTK_CSS);
        h.write(".config/gtk-3.0/settings.ini", "[Settings]\ngtk-theme-name=Pinky\n");
        h.write(".config/kitty/kitty.conf", "include colors.conf\n");
        h.write(".config/kitty/colors.conf", KITTY);
        h.write(".config/nvim/lua/plugins/colorscheme.lua", NVIM);
        h
    }

    fn path(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }

    fn write(&self, p: &str, s: &str) {
        let p = self.path(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    fn read(&self, p: &str) -> String {
        fs::read_to_string(self.path(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_themechanger"))
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", self.path("empty-path"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success(), "{args:?} failed\n{out}\n{}", String::from_utf8_lossy(&o.stderr));
        out
    }

    fn fails(&self, args: &[&str]) -> String {
        let o = self.run(args);
        // 1 = reported error; a panic would be 101 or a signal
        assert_eq!(o.status.code(), Some(1), "{args:?}: {o:?}");
        String::from_utf8_lossy(&o.stderr).into_owned()
    }

    fn apply_blue(&self) {
        self.ok(&["generate", "--color", "#2a7fff", "--save", "blue", "--apply"]);
    }

    fn backup_dir(&self) -> PathBuf {
        self.path(".local/share/themechanger/backups").join(self.read(".local/share/themechanger/baseline"))
    }
}

fn is_symlink(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink())
}

#[test]
fn apply_and_restore() {
    let h = Home::new();
    h.apply_blue();

    let theme = h.read(".local/share/themes/ThemeChanger/gtk-3.0/gtk.css");
    assert!(theme.starts_with("window { color: #") && !theme.contains("#ff6996"), "{theme}");
    assert_eq!(h.read(".local/share/themes/Pinky/gtk-3.0/gtk.css"), GTK_CSS);
    assert!(h.read(".config/gtk-4.0/gtk.css").contains("--accent-bg-color"));
    assert!(h.read(".config/gtk-3.0/settings.ini").contains("gtk-theme-name=ThemeChanger"));
    assert!(!h.read(".config/kitty/colors.conf").contains("#ff6996"));
    assert!(!h.read(".config/nvim/lua/plugins/colorscheme.lua").contains("#ff6996"));

    h.ok(&["restore"]);
    assert_eq!(h.read(".config/kitty/colors.conf"), KITTY);
    assert_eq!(h.read(".config/nvim/lua/plugins/colorscheme.lua"), NVIM);
    assert_eq!(h.read(".config/gtk-3.0/settings.ini"), "[Settings]\ngtk-theme-name=Pinky\n");
    // did not exist before the first apply
    assert!(!h.path(".config/gtk-4.0").exists());
    assert!(!h.path(".config/themechanger/current.toml").exists());
}

#[test]
fn applying_is_idempotent_and_never_pollutes_the_baseline() {
    let h = Home::new();
    h.apply_blue();
    let first = h.read(".local/share/themes/ThemeChanger/gtk-4.0/gtk.css");
    h.apply_blue();
    assert_eq!(h.read(".local/share/themes/ThemeChanger/gtk-4.0/gtk.css"), first);
    // created by the first apply, so it must not be mistaken for an original file
    assert!(!h.backup_dir().join("files/.config/gtk-4.0").exists());
}

#[test]
fn restore_saves_the_state_it_replaces() {
    let h = Home::new();
    h.write(".config/Kvantum/Mine/Mine.kvconfig", "[General]\n");
    h.apply_blue();
    h.write(".config/Kvantum/InstalledLater/x.kvconfig", "[General]\n");
    let out = h.ok(&["restore"]);
    assert!(!h.path(".config/Kvantum/InstalledLater").exists());
    let id = out.lines().find_map(|l| l.strip_prefix("the previous state was saved as ")).expect("safety backup");
    h.ok(&["restore", id]);
    assert!(h.path(".config/Kvantum/InstalledLater/x.kvconfig").exists());
}

#[test]
fn restore_of_a_damaged_backup_changes_nothing() {
    let h = Home::new();
    h.apply_blue();
    let live = h.read(".config/gtk-3.0/settings.ini");
    fs::remove_file(h.backup_dir().join("files/.config/nvim/lua/plugins/colorscheme.lua")).unwrap();
    assert!(h.fails(&["restore"]).contains("backup is missing"));
    assert_eq!(h.read(".config/gtk-3.0/settings.ini"), live);
}

#[test]
fn relative_symlinks_and_permissions() {
    let h = Home::new();
    let lua = ".config/nvim/lua/plugins/colorscheme.lua";
    h.write("dotfiles/colorscheme.lua", NVIM);
    fs::remove_file(h.path(lua)).unwrap();
    symlink("../../../../dotfiles/colorscheme.lua", h.path(lua)).unwrap();
    let kitty = h.path(".config/kitty/colors.conf");
    fs::set_permissions(&kitty, fs::Permissions::from_mode(0o600)).unwrap();

    h.apply_blue();
    assert!(!h.read(lua).contains("#ff6996"));
    assert_eq!(h.read("dotfiles/colorscheme.lua"), NVIM);
    assert_eq!(fs::metadata(&kitty).unwrap().permissions().mode() & 0o777, 0o600);

    h.ok(&["restore"]);
    assert!(is_symlink(&h.path(lua)));
}

#[test]
fn detect_keeps_the_source_theme_once_ours_is_active() {
    let h = Home::new();
    h.apply_blue();
    let out = h.ok(&["detect"]);
    assert!(out.contains("source_theme = \"Pinky\""), "{out}");
    // and it can repair a broken config
    h.write(".config/themechanger/config.toml", "not toml [");
    assert!(h.fails(&["targets"]).contains("config.toml"));
    h.ok(&["detect"]);
    h.ok(&["targets"]);
}

#[test]
fn palette_names_are_validated() {
    let h = Home::new();
    for name in ["original", "current", "../evil", ""] {
        h.fails(&["generate", "--color", "#2a7fff", "--save", name]);
    }
    assert!(!h.path(".config/themechanger/palettes/original.toml").exists());
    assert!(!h.path(".config/themechanger/evil.toml").exists());
    h.fails(&["set", "original", "accent=#ffffff"]);
    h.fails(&["generate", "--color", "é€"]);
}

#[test]
fn set_show_and_list() {
    let h = Home::new();
    h.apply_blue();
    h.ok(&["set", "blue", "accent=#010203", "color3=#040506"]);
    assert!(h.ok(&["show", "blue"]).contains("#010203"));
    assert!(!h.ok(&["show", "current"]).contains("#010203"));
    assert!(h.ok(&["list"]).contains("blue"));
    h.fails(&["set", "blue", "nope=#010203"]);
    h.fails(&["apply", "blue", "--only", "nope"]);
}
