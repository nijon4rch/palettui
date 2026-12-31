//! Neovim: recolor hex literals in the colorscheme/statusline plugin specs, then reload
//! running instances through their RPC sockets.

use super::Ctx;
use crate::recolor::Syntax;
use anyhow::Result;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn apply(ctx: &Ctx) -> Result<String> {
    let mut total = 0;
    for live in super::files(&ctx.cfg.nvim.files) {
        total += ctx.recolor_file(&live, &live, Syntax::Generic)?;
    }
    let n = reload(&ctx.cfg.nvim.reload_modules);
    Ok(format!("{total} colors in {} files, reloaded {n} running nvim", ctx.cfg.nvim.files.len()))
}

/// RPC sockets of our own instances: `$XDG_RUNTIME_DIR/nvim.*`, or `/tmp/nvim.<user>/<id>/nvim.*`
/// when no runtime dir is set.
fn sockets() -> Vec<PathBuf> {
    fn nvim_entries(dir: &Path) -> Vec<PathBuf> {
        let named = |p: &PathBuf| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("nvim"));
        entries(dir).into_iter().filter(named).collect()
    }
    fn entries(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
    }
    let mut v: Vec<PathBuf> = std::env::var_os("XDG_RUNTIME_DIR").map(|r| nvim_entries(Path::new(&r))).unwrap_or_default();
    for dir in nvim_entries(Path::new("/tmp")) {
        v.extend(entries(&dir).iter().flat_map(|id| nvim_entries(id)));
    }
    // /tmp is shared: never talk to another user's socket
    let uid = crate::util::current_uid();
    v.retain(|p| std::fs::metadata(p).is_ok_and(|m| m.file_type().is_socket() && Some(m.uid()) == uid));
    v
}

pub fn reload(modules: &[String]) -> usize {
    if modules.is_empty() || !crate::util::which("nvim") {
        return 0;
    }
    let list = modules.iter().map(|m| format!("\"{m}\"")).collect::<Vec<_>>().join(",");
    let lua = format!(
        "lua for _,m in ipairs({{{list}}}) do local ok,s=pcall(dofile,vim.fn.stdpath(\"config\")..\"/lua/\"..m..\".lua\") \
         if ok and type(s)==\"table\" and type(s.config)==\"function\" then pcall(s.config) end end"
    );
    let expr = format!("execute('{lua}')");
    let children: Vec<_> = sockets()
        .into_iter()
        .filter_map(|s| {
            Command::new("nvim")
                .arg("--server")
                .arg(&s)
                .args(["--remote-expr", &expr])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut ok = 0;
    for mut c in children {
        loop {
            match c.try_wait() {
                Ok(Some(st)) => {
                    if st.success() {
                        ok += 1
                    }
                    break;
                }
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = c.kill();
                    let _ = c.wait();
                    break;
                }
            }
        }
    }
    ok
}
