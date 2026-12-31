//! Steam: Adwaita-for-Steam `custom.css` (CSS variables).

use super::Ctx;
use anyhow::Result;

pub fn apply(ctx: &Ctx) -> Result<String> {
    Ok(format!("{} — restart Steam to see it", ctx.recolor_css_files(&ctx.cfg.steam.files)?))
}
