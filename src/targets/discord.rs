//! Discord: Vesktop / Vencord / BetterDiscord theme files (reloaded live by the client).

use super::Ctx;
use crate::recolor::Syntax;
use anyhow::Result;

pub fn apply(ctx: &Ctx) -> Result<String> {
    let mut out = vec![];
    for live in super::files(&ctx.cfg.discord.files) {
        let n = ctx.recolor_file(&live, &live, Syntax::Css)?;
        out.push(format!("{} ({n} colors)", crate::config::tilde(&live)));
    }
    Ok(out.join(", "))
}
