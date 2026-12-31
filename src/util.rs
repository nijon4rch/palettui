//! Filesystem / process helpers and a tiny order-preserving INI editor.

use anyhow::{Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Write atomically (temp file + rename). Replaces symlinks with real files.
/// Skips the write when the content is unchanged.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<bool> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_file()
        && meta.len() == data.len() as u64
        && fs::read(path).map(|old| old == data).unwrap_or(false)
    {
        return Ok(false);
    }
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).with_context(|| format!("creating {}", d.display()))?;
    }
    let tmp = path.with_file_name(format!(".{}.tc-tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    {
        let mut f = fs::File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
        f.write_all(data)?;
    }
    if let Ok(m) = fs::symlink_metadata(path)
        && m.file_type().is_dir()
    {
        fs::remove_dir_all(path)?;
    }
    fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(true)
}

/// Remove a file, symlink or directory if it exists.
pub fn remove_any(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_dir() => fs::remove_dir_all(path)?,
        Ok(_) => fs::remove_file(path)?,
        Err(_) => {}
    }
    Ok(())
}

pub fn exists_any(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Recursively copy, preserving symlinks as symlinks.
pub fn copy_tree(src: &Path, dst: &Path) -> Result<u64> {
    let meta = fs::symlink_metadata(src).with_context(|| format!("reading {}", src.display()))?;
    if let Some(d) = dst.parent() {
        fs::create_dir_all(d)?;
    }
    let ft = meta.file_type();
    if ft.is_symlink() {
        let target = fs::read_link(src)?;
        remove_any(dst)?;
        std::os::unix::fs::symlink(target, dst)?;
        Ok(0)
    } else if ft.is_dir() {
        fs::create_dir_all(dst)?;
        let mut n = 0;
        for e in fs::read_dir(src)? {
            let e = e?;
            n += copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(n)
    } else {
        remove_any(dst)?;
        fs::copy(src, dst).with_context(|| format!("copying {} -> {}", src.display(), dst.display()))
    }
}

/// List all entries below `root` (relative paths), files and symlinks only.
pub fn walk(root: &Path) -> Vec<PathBuf> {
    fn rec(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                rec(base, &p, out);
            } else if let Ok(r) = p.strip_prefix(base) {
                out.push(r.to_path_buf());
            }
        }
    }
    let mut v = Vec::new();
    rec(root, root, &mut v);
    v.sort();
    v
}

/// Run a command quietly; returns stdout on success.
pub fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn which(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
        .unwrap_or(false)
}

/// Processes owned by us: (pid, comm, argv).
pub fn processes() -> Vec<(u32, String, Vec<String>)> {
    let uid = unsafe_uid();
    let mut v = Vec::new();
    let Ok(rd) = fs::read_dir("/proc") else { return v };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let dir = e.path();
        if let Some(uid) = &uid
            && let Ok(st) = fs::read_to_string(dir.join("status"))
            && !st.lines().any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(1) == Some(uid.as_str()))
        {
            continue;
        }
        let comm = fs::read_to_string(dir.join("comm")).unwrap_or_default().trim().to_string();
        let argv = fs::read(dir.join("cmdline"))
            .map(|b| b.split(|&c| c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
            .unwrap_or_default();
        v.push((pid, comm, argv));
    }
    v
}

fn unsafe_uid() -> Option<String> {
    let st = fs::read_to_string("/proc/self/status").ok()?;
    st.lines().find(|l| l.starts_with("Uid:"))?.split_whitespace().nth(1).map(String::from)
}

pub fn signal(pid: u32, sig: &str) {
    let _ = Command::new("kill").args([&format!("-{sig}"), &pid.to_string()]).stderr(Stdio::null()).status();
}

// ---------------- INI ----------------

/// Minimal INI document that preserves line order, comments and unknown content.
pub struct Ini {
    lines: Vec<String>,
}

impl Ini {
    pub fn parse(s: &str) -> Ini {
        Ini { lines: s.lines().map(String::from).collect() }
    }

    pub fn load(path: &Path) -> Ini {
        Ini::parse(&fs::read_to_string(path).unwrap_or_default())
    }

    fn section_range(&self, section: &str) -> Option<(usize, usize)> {
        let header = format!("[{section}]");
        let start = self.lines.iter().position(|l| l.trim() == header)?;
        let end = self.lines[start + 1..]
            .iter()
            .position(|l| l.trim_start().starts_with('['))
            .map(|p| start + 1 + p)
            .unwrap_or(self.lines.len());
        Some((start, end))
    }

    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        let (s, e) = self.section_range(section)?;
        self.lines[s + 1..e].iter().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
    }

    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        let line = format!("{key}={value}");
        match self.section_range(section) {
            Some((s, e)) => {
                if let Some(i) = (s + 1..e).find(|&i| self.lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
                    self.lines[i] = line;
                } else {
                    // insert after last non-empty line of the section
                    let mut at = e;
                    while at > s + 1 && self.lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    self.lines.insert(at, line);
                }
            }
            None => {
                if self.lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    self.lines.push(String::new());
                }
                self.lines.push(format!("[{section}]"));
                self.lines.push(line);
            }
        }
    }

    pub fn to_string(&self) -> String {
        let mut s = self.lines.join("\n");
        s.push('\n');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ini_set() {
        let mut i = Ini::parse("[A]\nx=1\n\n[B]\ny=2\n");
        i.set("A", "x", "3");
        i.set("A", "z", "4");
        i.set("C", "w", "5");
        assert_eq!(i.to_string(), "[A]\nx=3\nz=4\n\n[B]\ny=2\n\n[C]\nw=5\n");
        assert_eq!(i.get("B", "y").as_deref(), Some("2"));
    }
}
