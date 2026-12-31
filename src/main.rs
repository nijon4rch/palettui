mod backup;
mod color;
mod config;
mod monet;
mod palette;
mod paths;
mod recolor;
mod targets;
mod tui;
mod util;
mod wallpaper;

use anyhow::{Context, Result, bail};
use backup::Baseline;
use clap::{Args, Parser, Subcommand};
use color::Rgb;
use config::Config;
use monet::{MonetOptions, Source, Style};
use palette::{Palette, Role};
use targets::Target;

#[derive(Parser)]
#[command(name = "themechanger", version, about = "System-wide color palette changer (TUI + CLI). Run without arguments for the TUI.")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Open the interactive TUI (default)
    Tui,
    /// Generate a Material You palette
    Generate {
        #[command(flatten)]
        generator: GenArgs,
        #[command(flatten)]
        out: OutArgs,
    },
    /// Generate a random palette
    Random {
        #[command(flatten)]
        out: OutArgs,
    },
    /// Apply a saved palette (name, path to .toml, or "original")
    Apply {
        palette: String,
        #[command(flatten)]
        sel: TargetSel,
    },
    /// Print a palette (default: currently applied)
    Show { palette: Option<String> },
    /// List saved palettes
    List,
    /// Edit colors of a saved palette: `set mytheme accent=#ff0080 bg=#100010`
    Set {
        palette: String,
        #[arg(required = true)]
        assignments: Vec<String>,
        /// Apply after editing
        #[arg(long)]
        apply: bool,
    },
    /// Show seed colors extracted from the wallpaper or an image
    Seeds { image: Option<String> },
    /// Back up all theme files (the first backup becomes the baseline)
    Backup {
        #[arg(long, default_value = "")]
        note: String,
        /// Make this backup the new baseline (only do this with un-themechanged files!)
        #[arg(long)]
        baseline: bool,
        /// Add newly configured paths to the existing baseline instead
        #[arg(long)]
        extend: bool,
    },
    /// List backups
    Backups,
    /// Restore a backup (default: the baseline, i.e. your original setup)
    Restore { id: Option<String> },
    /// Show targets and their status
    Targets,
    /// Re-detect the configuration from the running system
    Detect,
}

#[derive(Args, Clone)]
struct GenArgs {
    /// Seed from an image file
    #[arg(long, group = "src")]
    image: Option<String>,
    /// Seed from a key color
    #[arg(long, group = "src")]
    color: Option<String>,
    /// Build around a background color
    #[arg(long, group = "src")]
    bg: Option<String>,
    /// Scheme style: tonal-spot, vibrant, expressive, fidelity, content, rainbow, fruit-salad, neutral, monochrome
    #[arg(long, default_value = "tonal-spot")]
    style: String,
    #[arg(long)]
    light: bool,
    /// -1.0 .. 1.0
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    contrast: f64,
    /// Overall chroma multiplier
    #[arg(long, default_value_t = 1.0)]
    chroma_boost: f64,
    /// Background/surface saturation multiplier
    #[arg(long, default_value_t = 1.0)]
    bg_sat: f64,
    /// Accent saturation multiplier
    #[arg(long, default_value_t = 1.0)]
    accent_sat: f64,
    /// Pull terminal/status colors toward the accent hue (0..1)
    #[arg(long, default_value_t = 0.35)]
    harmony: f64,
    /// Use the N-th extracted image color as seed
    #[arg(long, default_value_t = 0)]
    seed: usize,
}

#[derive(Args, Clone)]
struct OutArgs {
    /// Save under this name
    #[arg(long)]
    save: Option<String>,
    /// Apply right away
    #[arg(long)]
    apply: bool,
    #[command(flatten)]
    sel: TargetSel,
}

#[derive(Args, Clone, Default)]
struct TargetSel {
    /// Only these targets (comma separated: gtk,kvantum,flatpak,steam,telegram,discord,nvim,kitty)
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Skip these targets
    #[arg(long, value_delimiter = ',')]
    skip: Vec<String>,
}

impl TargetSel {
    fn resolve(&self, cfg: &Config) -> Result<Vec<Target>> {
        let parse = |v: &[String]| -> Result<Vec<Target>> {
            v.iter().map(|s| Target::from_id(s.trim()).with_context(|| format!("unknown target '{s}'"))).collect()
        };
        let only = parse(&self.only)?;
        let skip = parse(&self.skip)?;
        let base: Vec<Target> = if only.is_empty() { Target::ALL.into_iter().filter(|t| t.enabled(cfg)).collect() } else { only };
        Ok(base.into_iter().filter(|t| !skip.contains(t)).collect())
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cmd = Cli::parse().cmd.unwrap_or(Cmd::Tui);
    if let Cmd::Detect = cmd {
        // must also work when the existing config is missing or broken
        let cfg = Config::detect(Config::load().ok().as_ref());
        cfg.save()?;
        println!("{}", toml::to_string_pretty(&cfg)?);
        return Ok(());
    }
    let cfg = Config::load_or_detect()?;
    match cmd {
        Cmd::Tui => tui::run(cfg)?,
        Cmd::Generate { generator, out } => {
            let opts = gen_options(&generator)?;
            let p = monet::generate(&opts)?;
            finish(&cfg, p, &out)?;
        }
        Cmd::Random { out } => finish(&cfg, monet::random(), &out)?,
        Cmd::Apply { palette, sel } => {
            let p = palette::resolve(&palette)?;
            apply(&cfg, &p, &sel.resolve(&cfg)?)?;
        }
        Cmd::Show { palette } => {
            let p = match palette {
                Some(n) => palette::resolve(&n)?,
                None => targets::current_palette().unwrap_or_else(palette::baseline),
            };
            print_palette(&p);
        }
        Cmd::List => {
            let cur = targets::current_palette();
            for n in std::iter::once("original".to_string()).chain(palette::list_palettes().into_iter().filter(|n| n != "original")) {
                if let Ok(p) = palette::resolve(&n) {
                    let mark = if cur.as_ref().is_some_and(|c| c.same_colors(&p)) { "*" } else { " " };
                    println!("{mark} {:<20} {}", n, swatch_line(&p));
                }
            }
        }
        Cmd::Set { palette, assignments, apply: do_apply } => {
            let is_file = palette.ends_with(".toml");
            if !is_file {
                palette::validate_name(&palette)?;
            }
            let mut p = palette::resolve(&palette)?;
            for a in &assignments {
                let (k, v) = a.split_once('=').with_context(|| format!("expected key=#hex, got '{a}'"))?;
                let c = Rgb::parse(v).with_context(|| format!("bad color '{v}'"))?;
                p.set(k.trim(), c)?;
            }
            let path = if is_file {
                std::path::PathBuf::from(&palette)
            } else {
                p.name = palette.clone();
                palette::palette_path(&palette)
            };
            p.save(&path)?;
            print_palette(&p);
            if do_apply {
                apply(&cfg, &p, &TargetSel::default().resolve(&cfg)?)?;
            }
        }
        Cmd::Seeds { image } => {
            let src = match image {
                Some(i) => Source::Image(i),
                None => Source::Wallpaper,
            };
            if let Some(p) = monet::source_image(&src) {
                println!("{}", p.display());
            }
            for (i, c) in monet::seeds(&src)?.iter().enumerate() {
                println!("  {i}: {} {}", block(*c), c);
            }
        }
        Cmd::Backup { note, baseline, extend } => {
            if extend {
                let added = backup::extend_baseline(&cfg, true)?;
                println!("added to baseline: {}", if added.is_empty() { "nothing new".into() } else { added.join(", ") });
            } else {
                let mode = if baseline { Baseline::Replace } else { Baseline::IfMissing };
                let m = backup::create(&cfg, &note, mode)?;
                println!(
                    "backup {} ({} paths){}",
                    m.id,
                    m.paths.len(),
                    if backup::baseline_id().as_deref() == Some(&m.id) { " [baseline]" } else { "" }
                );
                for p in &m.paths {
                    println!("  {p}");
                }
            }
        }
        Cmd::Backups => {
            let base = backup::baseline_id();
            for m in backup::list() {
                let b = if base.as_deref() == Some(&m.id) { " [baseline]" } else { "" };
                println!("{}{b}  {} paths  {}", m.id, m.paths.len(), m.note);
            }
        }
        Cmd::Restore { id } => {
            let (m, previous) = backup::restore(id.as_deref())?;
            println!("restored backup {} ({} paths)", m.id, m.paths.len());
            println!("the previous state was saved as {}", previous.id);
        }
        Cmd::Targets => {
            println!("baseline: {}", backup::baseline_id().unwrap_or_else(|| "none (created on first apply)".into()));
            for t in Target::ALL {
                println!("  [{}] {:<9} {}", if t.enabled(&cfg) { "x" } else { " " }, t.id(), t.label());
            }
            println!("config: {}", config::config_path().display());
        }
        Cmd::Detect => unreachable!("handled above"),
    }
    Ok(())
}

fn gen_options(g: &GenArgs) -> Result<MonetOptions> {
    let source = if let Some(i) = &g.image {
        Source::Image(i.clone())
    } else if let Some(c) = &g.color {
        Source::Color(c.clone())
    } else if let Some(b) = &g.bg {
        Source::Background(b.clone())
    } else {
        Source::Wallpaper
    };
    Ok(MonetOptions {
        source,
        style: Style::from_name(&g.style).with_context(|| format!("unknown style '{}'", g.style))?,
        dark: !g.light,
        contrast: g.contrast,
        chroma_boost: g.chroma_boost,
        bg_saturation: g.bg_sat,
        accent_saturation: g.accent_sat,
        harmony: g.harmony,
        seed_index: g.seed,
    })
}

fn finish(cfg: &Config, mut p: Palette, out: &OutArgs) -> Result<()> {
    if let Some(n) = &out.save {
        palette::validate_name(n)?;
        p.name = n.clone();
        p.save(&palette::palette_path(n))?;
        println!("saved {}", palette::palette_path(n).display());
    }
    print_palette(&p);
    if out.apply {
        apply(cfg, &p, &out.sel.resolve(cfg)?)?;
    }
    Ok(())
}

fn apply(cfg: &Config, p: &Palette, only: &[Target]) -> Result<()> {
    let start = std::time::Instant::now();
    if only.is_empty() {
        bail!("no targets selected");
    }
    let reports = targets::apply(cfg, p, only)?;
    let mut failed = 0;
    for r in &reports {
        match &r.result {
            Ok(m) => println!("  \x1b[32m✓\x1b[0m {:<9} {:>4}ms  {m}", r.target.id(), r.millis),
            Err(e) => {
                failed += 1;
                println!("  \x1b[31m✗\x1b[0m {:<9} {:>4}ms  {e:#}", r.target.id(), r.millis)
            }
        }
    }
    println!("applied in {}ms", start.elapsed().as_millis());
    if failed > 0 {
        bail!("{failed} target(s) failed");
    }
    Ok(())
}

fn block(c: Rgb) -> String {
    format!("\x1b[48;2;{};{};{}m    \x1b[0m", c.r, c.g, c.b)
}

fn swatch_line(p: &Palette) -> String {
    [Role::Bg, Role::Surface, Role::Fg, Role::Accent, Role::AccentBright, Role::Secondary, Role::Tertiary]
        .iter()
        .map(|r| format!("\x1b[48;2;{};{};{}m  \x1b[0m", p[*r].r, p[*r].g, p[*r].b))
        .collect()
}

fn print_palette(p: &Palette) {
    println!("{} ({})", if p.name.is_empty() { "unnamed" } else { &p.name }, if p.dark { "dark" } else { "light" });
    for r in Role::ALL {
        let c = p[*r];
        let bg = p[Role::Bg];
        println!("  {} \x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m {:<16}\x1b[0m {}", block(c), c.r, c.g, c.b, bg.r, bg.g, bg.b, r.name(), c);
    }
    let line = |range: std::ops::Range<usize>| range.map(|i| block(p.ansi[i])).collect::<String>();
    println!("  terminal {}\n           {}", line(0..8), line(8..16));
}
