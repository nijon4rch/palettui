//! Steam: Adwaita-for-Steam `custom.css` (CSS variables).

use super::Ctx;
use crate::recolor::Syntax;
use anyhow::Result;

pub fn apply(ctx: &Ctx) -> Result<String> {
    let mut out = vec![];
    for live in super::files(&ctx.cfg.steam.files) {
        let n = ctx.recolor_file(&live, &live, Syntax::Css)?;
        out.push(format!("{} ({n} colors)", crate::config::tilde(&live)));
    }
    Ok(format!("{} — restart Steam to see it", out.join(", ")))
}
