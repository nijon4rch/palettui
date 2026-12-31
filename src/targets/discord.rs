//! Discord: Vesktop / Vencord / BetterDiscord theme files (reloaded live by the client).

use super::Ctx;
use anyhow::Result;

pub fn apply(ctx: &Ctx) -> Result<String> {
    ctx.recolor_css_files(&ctx.cfg.discord.files)
}
