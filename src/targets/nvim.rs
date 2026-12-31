//! Neovim: recolor hex literals in the colorscheme/statusline plugin specs, then reload
//! running instances through their RPC sockets.

use super::Ctx;
use crate::recolor::Syntax;
use anyhow::Result;
use std::path::PathBuf;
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

fn sockets() -> Vec<PathBuf> {
    let mut v = vec![];
    let mut dirs = vec![];
    if let Some(r) = std::env::var_os("XDG_RUNTIME_DIR") {
        dirs.push(PathBuf::from(r));
    }
    if let Ok(rd) = std::fs::read_dir("/tmp") {
        dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("nvim"))));
    }
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let p = e.path();
            if n.starts_with("nvim") {
                if p.is_dir() {
                    v.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
                } else {
                    v.push(p);
                }
            }
        }
    }
    use std::os::unix::fs::FileTypeExt;
    v.retain(|p| std::fs::metadata(p).map(|m| m.file_type().is_socket()).unwrap_or(false));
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
                    break;
                }
            }
        }
    }
    ok
}
