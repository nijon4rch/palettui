//! Material You ("monet") palette generation on top of `material-colors` (HCT).

use crate::color::{Oklch, Rgb};
use crate::palette::{Palette, Role};
use anyhow::{Context, Result, bail};
use material_colors::color::Rgb as MRgb;
use material_colors::dynamic_color::{DynamicScheme, Variant};
use material_colors::hct::Hct;
use material_colors::palette::TonalPalette;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The current wallpaper.
    Wallpaper,
    /// Any image file.
    Image(String),
    /// A key (seed) color.
    Color(String),
    /// A background color: the neutral palette and background tone are pinned to it.
    Background(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    TonalSpot,
    Vibrant,
    Expressive,
    Fidelity,
    Content,
    Rainbow,
    FruitSalad,
    Neutral,
    Monochrome,
}

impl Style {
    pub const ALL: [Style; 9] = [
        Style::TonalSpot,
        Style::Vibrant,
        Style::Expressive,
        Style::Fidelity,
        Style::Content,
        Style::Rainbow,
        Style::FruitSalad,
        Style::Neutral,
        Style::Monochrome,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Style::TonalSpot => "tonal-spot",
            Style::Vibrant => "vibrant",
            Style::Expressive => "expressive",
            Style::Fidelity => "fidelity",
            Style::Content => "content",
            Style::Rainbow => "rainbow",
            Style::FruitSalad => "fruit-salad",
            Style::Neutral => "neutral",
            Style::Monochrome => "monochrome",
        }
    }

    pub fn from_name(s: &str) -> Option<Style> {
        Style::ALL.into_iter().find(|v| v.name() == s || v.name().replace('-', "") == s.replace(['-', '_'], ""))
    }

    fn variant(self) -> Variant {
        match self {
            Style::TonalSpot => Variant::TonalSpot,
            Style::Vibrant => Variant::Vibrant,
            Style::Expressive => Variant::Expressive,
            Style::Fidelity => Variant::Fidelity,
            Style::Content => Variant::Content,
            Style::Rainbow => Variant::Rainbow,
            Style::FruitSalad => Variant::FruitSalad,
            Style::Neutral => Variant::Neutral,
            Style::Monochrome => Variant::Monochrome,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonetOptions {
    pub source: Source,
    pub style: Style,
    pub dark: bool,
    /// -1.0 (reduced) .. 1.0 (high)
    pub contrast: f64,
    /// Multiplies the chroma of everything (0 = greyscale, 1 = as generated).
    pub chroma_boost: f64,
    /// Multiplies the chroma of backgrounds/surfaces (neutral palettes).
    pub bg_saturation: f64,
    /// Multiplies the chroma of accents (primary/secondary/tertiary).
    pub accent_saturation: f64,
    /// How strongly terminal & status colors are pulled toward the accent hue (0..1).
    pub harmony: f64,
    /// Which extracted image color to use as seed (0 = best).
    pub seed_index: usize,
}

impl Default for MonetOptions {
    fn default() -> Self {
        MonetOptions {
            source: Source::Wallpaper,
            style: Style::TonalSpot,
            dark: true,
            contrast: 0.0,
            chroma_boost: 1.0,
            bg_saturation: 1.0,
            accent_saturation: 1.0,
            harmony: 0.35,
            seed_index: 0,
        }
    }
}

fn m2c(c: MRgb) -> Rgb {
    Rgb::new(c.red, c.green, c.blue)
}

fn c2m(c: Rgb) -> MRgb {
    MRgb::new(c.r, c.g, c.b)
}

// ---------------- image seeds (cached by path + mtime) ----------------

type SeedCache = HashMap<String, Vec<Rgb>>;
static SEED_CACHE: LazyLock<Mutex<SeedCache>> = LazyLock::new(Default::default);

/// Ranked seed colors of an image (Celebi quantizer + Material scoring).
pub fn image_seeds(path: &Path) -> Result<Vec<Rgb>> {
    let meta = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    let key = format!("{}:{mtime}:{}", path.display(), meta.len());
    if let Some(v) = SEED_CACHE.lock().unwrap().get(&key) {
        return Ok(v.clone());
    }
    let disk = crate::paths::cache_dir().join("seeds.toml");
    let mut disk_map: HashMap<String, Vec<String>> =
        std::fs::read_to_string(&disk).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default();
    if let Some(v) = disk_map.get(&key) {
        let seeds: Vec<Rgb> = v.iter().filter_map(|s| Rgb::parse(s)).collect();
        if !seeds.is_empty() {
            SEED_CACHE.lock().unwrap().insert(key, seeds.clone());
            return Ok(seeds);
        }
    }
    let img = image::ImageReader::open(path)?.with_guessed_format()?.decode().with_context(|| format!("decoding {}", path.display()))?;
    let small = img.thumbnail(128, 128).into_rgb8();
    let pixels: Vec<MRgb> = small.pixels().map(|p| MRgb::new(p[0], p[1], p[2])).collect();
    use material_colors::quantize::{Quantizer, QuantizerCelebi};
    let q = QuantizerCelebi::quantize(&pixels, 128);
    let ranked = material_colors::score::Score::score(&q.color_to_count, Some(6), None, None);
    let seeds: Vec<Rgb> = ranked.into_iter().map(m2c).collect();
    if disk_map.len() >= 64 {
        disk_map.clear();
    }
    disk_map.insert(key.clone(), seeds.iter().map(|c| c.hex()).collect());
    if let Ok(s) = toml::to_string(&disk_map) {
        let _ = crate::util::write_atomic(&disk, s.as_bytes());
    }
    SEED_CACHE.lock().unwrap().insert(key, seeds.clone());
    Ok(seeds)
}

pub fn source_image(src: &Source) -> Option<PathBuf> {
    match src {
        Source::Wallpaper => crate::wallpaper::detect().into_iter().next(),
        Source::Image(p) => Some(crate::paths::expand(p)),
        _ => None,
    }
}

/// Seed colors offered by the source (several for images, one otherwise).
pub fn seeds(src: &Source) -> Result<Vec<Rgb>> {
    match src {
        Source::Wallpaper | Source::Image(_) => {
            let p = source_image(src).context("no wallpaper found (is swaybg/swww/hyprpaper running?)")?;
            image_seeds(&p)
        }
        Source::Color(c) => Ok(vec![Rgb::parse(c).with_context(|| format!("bad color '{c}'"))?]),
        Source::Background(c) => {
            let bg = Rgb::parse(c).with_context(|| format!("bad color '{c}'"))?;
            let h = Hct::new(c2m(bg));
            // seed: same hue, vivid
            Ok(vec![m2c(Hct::from(h.get_hue(), h.get_chroma().max(48.0), 60.0).into())])
        }
    }
}

// ---------------- generation ----------------

struct Pal {
    p: TonalPalette,
}

impl Pal {
    fn new(base: &TonalPalette, mult: f64) -> Pal {
        Pal { p: TonalPalette::of(base.hue(), (base.chroma() * mult).max(0.0)) }
    }
    fn of(h: f64, c: f64) -> Pal {
        Pal { p: TonalPalette::of(h, c.max(0.0)) }
    }
    fn t(&self, tone: f64) -> Rgb {
        m2c(self.p.get_hct(tone.clamp(0.0, 100.0)).into())
    }
}

pub fn generate(o: &MonetOptions) -> Result<Palette> {
    let seeds = seeds(&o.source)?;
    if seeds.is_empty() {
        bail!("no seed colors");
    }
    let seed = seeds[o.seed_index.min(seeds.len() - 1)];
    Ok(from_seed(seed, o))
}

/// Tone for a role: given for dark mode, mirrored for light.
fn tone(dark: bool, t: f64) -> f64 {
    if dark { t } else { 100.0 - t }
}

pub fn from_seed(seed: Rgb, o: &MonetOptions) -> Palette {
    use Role::*;
    let bg_exact = match &o.source {
        Source::Background(c) => Rgb::parse(c),
        _ => None,
    };
    // a background color decides light vs dark by itself
    let d = bg_exact.map_or(o.dark, Rgb::is_dark);
    let scheme = DynamicScheme::by_variant(c2m(seed), &o.style.variant(), d, Some(o.contrast.clamp(-1.0, 1.0)));
    let boost = o.chroma_boost.max(0.0);
    let acc = o.accent_saturation.max(0.0) * boost;
    let neu = o.bg_saturation.max(0.0) * boost;

    let pri = Pal::new(&scheme.primary_palette, acc);
    let sec = Pal::new(&scheme.secondary_palette, acc);
    let ter = Pal::new(&scheme.tertiary_palette, acc);
    let err = Pal::new(&scheme.error_palette, boost);
    let mut n = Pal::new(&scheme.neutral_palette, neu);
    let mut nv = Pal::new(&scheme.neutral_variant_palette, neu);
    let vivid = Pal::of(scheme.primary_palette.hue(), (scheme.primary_palette.chroma().max(48.0) * 1.4 * acc).min(130.0));

    // contrast widens the gap between surfaces and text
    let k = o.contrast.clamp(-1.0, 1.0);
    let mut bg_tone = 6.0 - 2.0 * k;
    let mut step = 5.0;

    if let Some(bg) = bg_exact {
        let h = Hct::new(c2m(bg));
        n = Pal::of(h.get_hue(), h.get_chroma() * o.bg_saturation.max(0.0));
        nv = Pal::of(h.get_hue(), (h.get_chroma() * 0.6 * o.bg_saturation.max(0.0)).max(4.0));
        bg_tone = tone(d, h.get_tone());
        step = if bg_tone > 30.0 { 4.0 } else { 5.0 };
    }
    let surf = |i: f64| {
        let t = bg_tone + step * i;
        n.t(tone(d, t))
    };

    let mut p = Palette::original_pink();
    p.name = String::new();
    p.dark = d;
    p.generator = Some(o.clone());
    p[Bg] = bg_exact.unwrap_or_else(|| surf(0.0));
    p[BgDim] = n.t(tone(d, (bg_tone - 3.0).max(1.0)));
    p[Surface] = surf(1.2);
    p[SurfaceHigh] = surf(2.2);
    p[SurfaceHighest] = surf(3.2);
    p[Fg] = pri.t(tone(d, 80.0 + 5.0 * k));
    p[FgBright] = nv.t(tone(d, 93.0 + 3.0 * k));
    p[FgMuted] = nv.t(tone(d, 65.0 + 5.0 * k));
    p[Accent] = pri.t(tone(d, 70.0));
    p[AccentBright] = vivid.t(tone(d, 58.0));
    p[AccentDim] = pri.t(tone(d, 25.0));
    p[AccentFg] = pri.t(tone(d, 10.0));
    p[Secondary] = sec.t(tone(d, 75.0));
    p[Tertiary] = ter.t(tone(d, 70.0));
    p[Error] = err.t(tone(d, 72.0));

    let primary_hue = scheme.primary_palette.hue();
    let chroma = (scheme.primary_palette.chroma().clamp(36.0, 80.0) * boost).min(120.0);
    let harmonized = |hue: f64, t: f64, cmul: f64| {
        let diff = crate::color::hue_diff(hue as f32, primary_hue as f32) as f64;
        // like Material's harmonize: rotate toward the accent, but never more than 40° · harmony
        let hm = o.harmony.clamp(0.0, 1.0);
        let h = hue + diff.signum() * (diff.abs() * hm).min(40.0 * hm);
        Pal::of(h, chroma * cmul).t(tone(d, t))
    };
    p[Warning] = harmonized(90.0, 80.0, 0.9);
    p[Success] = harmonized(145.0, 75.0, 0.8);
    p[Info] = harmonized(255.0, 72.0, 0.9);

    // terminal
    let hues = [25.0, 145.0, 95.0, 265.0, 330.0, 200.0];
    p.ansi[0] = if d { p[Bg] } else { n.t(20.0) };
    p.ansi[8] = if d { nv.t(55.0) } else { nv.t(45.0) };
    p.ansi[7] = if d { nv.t(85.0) } else { nv.t(30.0) };
    p.ansi[15] = if d { n.t(97.0) } else { n.t(10.0) };
    for (i, h) in hues.iter().enumerate() {
        p.ansi[1 + i] = harmonized(*h, 72.0, 1.0);
        p.ansi[9 + i] = harmonized(*h, 82.0, 0.8);
    }
    p
}

/// A random but coherent palette.
pub fn random_options() -> (Rgb, MonetOptions) {
    let mut rng = fastrand::Rng::new();
    let styles = [
        Style::TonalSpot,
        Style::TonalSpot,
        Style::Vibrant,
        Style::Vibrant,
        Style::Expressive,
        Style::Fidelity,
        Style::Content,
        Style::Rainbow,
        Style::FruitSalad,
    ];
    let hue = rng.f64() * 360.0;
    let seed = Oklch::new(0.55 + rng.f32() * 0.2, 0.08 + rng.f32() * 0.14, hue as f32).to_rgb();
    let o = MonetOptions {
        source: Source::Color(seed.hex()),
        style: styles[rng.usize(..styles.len())],
        dark: rng.f32() < 0.85,
        contrast: 0.0,
        chroma_boost: 0.8 + rng.f64() * 0.7,
        bg_saturation: 0.5 + rng.f64() * 3.5,
        accent_saturation: 0.8 + rng.f64() * 0.7,
        harmony: rng.f64() * 0.6,
        seed_index: 0,
    };
    (seed, o)
}

pub fn random() -> Palette {
    let (seed, o) = random_options();
    from_seed(seed, &o)
}

/// Nudge a color in OKLCH (used by the editor).
pub fn nudge(c: Rgb, dl: f32, dc: f32, dh: f32) -> Rgb {
    let mut l = c.oklch();
    l.l = (l.l + dl).clamp(0.0, 1.0);
    l.c = (l.c + dc).clamp(0.0, 0.37);
    l.h = (l.h + dh).rem_euclid(360.0);
    l.to_rgb()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed() -> Rgb {
        Rgb::new(0x2a, 0x7f, 0xff)
    }

    #[test]
    fn every_style_is_readable_in_both_modes() {
        for style in Style::ALL {
            for dark in [true, false] {
                let p = from_seed(seed(), &MonetOptions { style, dark, ..Default::default() });
                let what = format!("{} dark={dark}", style.name());
                assert_eq!(p[Role::Bg].is_dark(), dark, "{what}");
                assert!(p[Role::Fg].contrast(p[Role::Bg]) >= 4.5, "{what}: {} on {}", p[Role::Fg], p[Role::Bg]);
                assert!(p[Role::AccentFg].contrast(p[Role::Accent]) >= 4.5, "{what}");
            }
        }
    }

    #[test]
    fn background_source_pins_background_and_mode() {
        for (bg, dark) in [("#120018", true), ("#fff0f5", false), ("#808080", true), ("#8a8a8a", false)] {
            // the requested mode is ignored: the color decides
            let o = MonetOptions { source: Source::Background(bg.into()), dark: !dark, ..Default::default() };
            let p = generate(&o).unwrap();
            assert_eq!((p[Role::Bg].hex().as_str(), p.dark), (bg, dark));
            let (l, surface) = (p[Role::Bg].luminance(), p[Role::Surface].luminance());
            assert_eq!(surface > l, dark, "surfaces must move away from the background: {bg} {}", p[Role::Surface]);
        }
    }

    #[test]
    fn style_names_roundtrip() {
        for s in Style::ALL {
            assert_eq!(Style::from_name(s.name()), Some(s));
        }
        assert_eq!(Style::from_name("fruit_salad"), Some(Style::FruitSalad));
    }
}
