//! Anchor-based recolor engine.
//!
//! Every color literal found in a theme file is matched to the nearest *anchor* (a role color
//! of the source palette) in OKLab. Its offset from that anchor (ΔL, chroma ratio, Δhue in
//! OKLCH) is re-applied to the same role of the target palette. Layout, alpha and syntax stay
//! untouched; recoloring with the source palette itself is a byte-for-byte no-op.

use crate::color::{Oklab, Oklch, Rgb, hue_diff};
use crate::palette::{Palette, Role};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

const THRESHOLD: f32 = 0.14;
const NEUTRAL_C: f32 = 0.025;

#[derive(Clone)]
struct Anchor {
    lab: Oklab,
    src: Oklch,
    dst: Oklch,
    same: bool,
}

#[derive(Clone)]
pub struct Mapper {
    anchors: Vec<Anchor>,
    /// Light/dark polarity differs between source and target.
    flip: bool,
    identity: bool,
}

impl Mapper {
    pub fn new(src: &Palette, dst: &Palette) -> Mapper {
        let mut anchors: Vec<Anchor> = Vec::new();
        for &r in Role::ALL {
            if !r.is_anchor() {
                continue;
            }
            let s = src[r];
            let lab = s.oklab();
            let lch = lab.lch();
            // neutral anchors (pure white/black/grey) would capture overlays & shadows
            if lch.c < 0.012 {
                continue;
            }
            if anchors.iter().any(|a| a.lab.dist(lab) < 0.004) {
                continue;
            }
            anchors.push(Anchor { lab, src: lch, dst: dst[r].oklch(), same: s == dst[r] });
        }
        let flip = src.dark != dst.dark;
        let identity = !flip && anchors.iter().all(|a| a.same);
        Mapper { anchors, flip, identity }
    }

    pub fn is_identity(&self) -> bool {
        self.identity
    }

    /// New color for `c`, or `None` to keep the original text untouched.
    pub fn map(&self, c: Rgb) -> Option<Rgb> {
        if self.identity {
            return None;
        }
        let lab = c.oklab();
        let lch = lab.lch();
        let (mut best, mut bd) = (usize::MAX, f32::MAX);
        for (i, a) in self.anchors.iter().enumerate() {
            let d = a.lab.dist(lab);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        let neutral = lch.c < NEUTRAL_C;
        if best == usize::MAX || bd > THRESHOLD || (neutral && bd > 0.04) {
            if neutral && self.flip {
                // keep greys readable when switching between dark and light
                let out = Oklch::new(1.0 - lch.l, lch.c, lch.h).to_rgb();
                return (out != c).then_some(out);
            }
            return None;
        }
        let a = &self.anchors[best];
        if a.same && !self.flip {
            return None;
        }
        let dl = lch.l - a.src.l;
        let l = if self.flip { a.dst.l - dl } else { a.dst.l + dl };
        let ch = if a.src.c > 0.02 { a.dst.c * (lch.c / a.src.c) } else { (a.dst.c + lch.c - a.src.c).max(0.0) };
        let dh = if a.src.c < 0.03 || lch.c < 0.03 { 0.0 } else { hue_diff(a.src.h, lch.h) };
        let out = Oklch::new(l, ch.min(0.37), a.dst.h + dh).to_rgb();
        (out != c).then_some(out)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Syntax {
    /// CSS: colors only in declaration values / @define-color, plus rgb()/hsl() and bare HSL triples
    Css,
    /// SVG/XML: any hex except fragment references (`url(#id)`, `href="#id"`)
    Xml,
    /// INI / Lua / conf: any standalone hex literal
    Generic,
    /// Like Generic, but 8-digit hex is Qt's #AARRGGBB
    QtArgb,
}

#[inline]
fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Try to read a hex color at `i` (which must be '#'). Returns (length incl '#', rgb).
fn read_hex(s: &[u8], i: usize, syn: Syntax) -> Option<(usize, Rgb)> {
    if i > 0 && (s[i - 1].is_ascii_alphanumeric() || s[i - 1] == b'&' || s[i - 1] == b'_') {
        return None;
    }
    let mut j = i + 1;
    while j < s.len() && s[j].is_ascii_hexdigit() {
        j += 1;
    }
    let n = j - i - 1;
    if !matches!(n, 3 | 6 | 8) {
        return None;
    }
    if j < s.len() && is_ident(s[j]) {
        return None;
    }
    if matches!(syn, Syntax::Xml | Syntax::Css) {
        let pre = &s[i.saturating_sub(6)..i];
        if pre.ends_with(b"url(") || pre.ends_with(b"href=\"") || pre.ends_with(b"href='") {
            return None;
        }
    }
    let hex = std::str::from_utf8(&s[i + 1..j]).ok()?;
    let rgb = if n == 8 && syn == Syntax::QtArgb { Rgb::parse(&hex[2..])? } else { Rgb::parse(hex)? };
    Some((n + 1, rgb))
}

fn write_hex(out: &mut String, orig: &str, c: Rgb, syn: Syntax) {
    let upper = orig.bytes().any(|b| (b'A'..=b'F').contains(&b));
    let body = if upper { c.hex_upper() } else { c.hex() };
    match orig.len() {
        9 if syn == Syntax::QtArgb => {
            out.push_str(&orig[..3]);
            out.push_str(&body[1..]);
        }
        9 => {
            out.push_str(&body);
            out.push_str(&orig[7..]);
        }
        _ => out.push_str(&body),
    }
}

fn fmt_num(v: f32) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-4 { format!("{}", r.round() as i64) } else { format!("{r:.1}") }
}

fn parse_num(s: &str) -> Option<(f32, bool)> {
    let s = s.trim();
    let (s, pct) = match s.strip_suffix('%') {
        Some(x) => (x, true),
        None => (s.strip_suffix("deg").unwrap_or(s), false),
    };
    s.trim().parse::<f32>().ok().map(|v| (v, pct))
}

/// Parse args of rgb()/hsl(): returns ([c1,c2,c3], separator, tail after the third component)
fn split_args(args: &str) -> Option<([(f32, bool); 3], String, String)> {
    if args.contains(',') {
        let parts: Vec<&str> = args.splitn(4, ',').collect();
        if parts.len() < 3 {
            return None;
        }
        let ws = parts[1].len() - parts[1].trim_start().len();
        let sep = format!(",{}", &parts[1][..ws]);
        let tail = if parts.len() == 4 {
            format!(",{}", parts[3])
        } else {
            parts[2][parts[2].trim_end().len()..].to_string()
        };
        Some(([parse_num(parts[0])?, parse_num(parts[1])?, parse_num(parts[2])?], sep, tail))
    } else {
        let (main, alpha) = match args.find('/') {
            Some(k) => (&args[..k], &args[k..]),
            None => (args, ""),
        };
        let comps: Vec<&str> = main.split_whitespace().collect();
        if comps.len() != 3 {
            return None;
        }
        let trail = &main[main.trim_end().len()..];
        Some(([parse_num(comps[0])?, parse_num(comps[1])?, parse_num(comps[2])?], " ".into(), format!("{trail}{alpha}")))
    }
}

/// Try a color function at `i` (`rgb(`, `rgba(`, `hsl(`, `hsla(`). Returns (consumed, replacement).
fn color_fn(s: &str, i: usize, m: &Mapper) -> Option<(usize, Option<String>)> {
    let b = s.as_bytes();
    if i > 0 && is_ident(b[i - 1]) {
        return None;
    }
    let rest = &s[i..];
    let name_len = ["rgba(", "rgb(", "hsla(", "hsl("]
        .iter()
        .find(|p| rest.len() >= p.len() && rest[..p.len()].eq_ignore_ascii_case(p))?
        .len();
    let name = &rest[..name_len - 1];
    let close = rest[name_len..].find(')')? + name_len;
    let args = &rest[name_len..close];
    if args.contains('(') {
        return None; // nested (e.g. `hsl(from hsl(..) ...)`): let the scanner descend
    }
    let (v, sep, tail) = split_args(args)?;
    let is_hsl = name.to_ascii_lowercase().starts_with("hsl");
    let src = if is_hsl {
        if !v[1].1 || !v[2].1 {
            return None;
        }
        Rgb::from_hsl(v[0].0, v[1].0 / 100.0, v[2].0 / 100.0)
    } else {
        if v.iter().any(|x| x.1) {
            return None;
        }
        let q = |x: f32| x.round().clamp(0.0, 255.0) as u8;
        Rgb::new(q(v[0].0), q(v[1].0), q(v[2].0))
    };
    let consumed = close + 1;
    let Some(new) = m.map(src) else { return Some((consumed, None)) };
    let lead = &args[..args.len() - args.trim_start().len()];
    let body = if is_hsl {
        let (h, sa, l) = new.hsl();
        format!("{}{sep}{}%{sep}{}%", fmt_num(h), fmt_num(sa * 100.0), fmt_num(l * 100.0))
    } else {
        format!("{}{sep}{}{sep}{}", new.r, new.g, new.b)
    };
    Some((consumed, Some(format!("{name}({lead}{body}{tail})"))))
}

static BARE_HSL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*)(\d+(?:\.\d+)?)(\s*,\s*)(\d+(?:\.\d+)?)%(\s*,\s*)(\d+(?:\.\d+)?)%(\s*)$").unwrap());

/// `--var: 342, 100%, 70.6%` (bare HSL triples used by Material-Discord & co.)
fn bare_hsl(value: &str, m: &Mapper) -> Option<String> {
    let c = BARE_HSL.captures(value)?;
    let f = |i: usize| c[i].parse::<f32>().ok();
    let src = Rgb::from_hsl(f(2)?, f(4)? / 100.0, f(6)? / 100.0);
    let new = m.map(src)?;
    let (h, s, l) = new.hsl();
    Some(format!("{}{}{}{}%{}{}%{}", &c[1], fmt_num(h), &c[3], fmt_num(s * 100.0), &c[5], fmt_num(l * 100.0), &c[7]))
}

/// Recolor any text. Returns the recolored text and the number of colors changed.
pub fn recolor(text: &str, syn: Syntax, m: &Mapper) -> (String, usize) {
    if m.is_identity() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len() + 64);
    let n = match syn {
        Syntax::Css => scan_css(text, m, &mut out),
        _ => scan_generic(text, syn, m, &mut out),
    };
    if syn == Syntax::Css {
        let (s, k) = hue_groups(&out, m);
        return (s, n + k);
    }
    (out, n)
}

fn scan_generic(text: &str, syn: Syntax, m: &Mapper, out: &mut String) -> usize {
    let b = text.as_bytes();
    let mut last = 0;
    let mut changed = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#'
            && let Some((len, c)) = read_hex(b, i, syn)
        {
            if let Some(new) = m.map(c) {
                out.push_str(&text[last..i]);
                write_hex(out, &text[i..i + len], new, syn);
                last = i + len;
                changed += 1;
            }
            i += len;
            continue;
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    changed
}

fn scan_css(text: &str, m: &Mapper, out: &mut String) -> usize {
    let b = text.as_bytes();
    let mut last = 0;
    let mut changed = 0;
    let mut depth = 0i32;
    let mut in_value = false;
    let mut define = false;
    let mut i = 0;
    macro_rules! emit {
        ($upto:expr, $s:expr, $next:expr) => {{
            out.push_str(&text[last..$upto]);
            out.push_str(&$s);
            last = $next;
            changed += 1;
        }};
    }
    while i < b.len() {
        let ch = b[i];
        match ch {
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = text[i + 2..].find("*/").map(|k| i + 2 + k + 2).unwrap_or(b.len());
                // colors in comments are documentation; keep them truthful
                let mut tmp = String::new();
                let k = scan_generic(&text[i..end], Syntax::Xml, m, &mut tmp);
                if k > 0 {
                    emit!(i, tmp, end);
                    changed += k - 1;
                }
                i = end;
                continue;
            }
            b'"' | b'\'' => {
                let end = text[i + 1..].find(ch as char).map(|k| i + 1 + k + 1).unwrap_or(b.len());
                i = end;
                continue;
            }
            b'{' => {
                depth += 1;
                in_value = false;
                define = false;
            }
            b'}' => {
                depth = (depth - 1).max(0);
                in_value = false;
            }
            b';' => {
                in_value = false;
                define = false;
            }
            b'@' if text[i..].starts_with("@define-color") => {
                define = true;
            }
            b':' if depth > 0 && !in_value => {
                in_value = true;
                // custom property holding a bare HSL triple?
                let mut k = i;
                while k > 0 && is_ident(b[k - 1]) {
                    k -= 1;
                }
                if text[k..i].starts_with("--") {
                    let end = text[i + 1..].find([';', '}']).map(|e| i + 1 + e).unwrap_or(b.len());
                    if let Some(rep) = bare_hsl(&text[i + 1..end], m) {
                        emit!(i + 1, rep, end);
                        i = end;
                        continue;
                    }
                }
            }
            b'#' if in_value || define => {
                if let Some((len, c)) = read_hex(b, i, Syntax::Css) {
                    if let Some(new) = m.map(c) {
                        let mut s = String::new();
                        write_hex(&mut s, &text[i..i + len], new, Syntax::Css);
                        emit!(i, s, i + len);
                    }
                    i += len;
                    continue;
                }
            }
            b'r' | b'R' | b'h' | b'H' if in_value || define => {
                if let Some((consumed, rep)) = color_fn(text, i, m) {
                    if let Some(rep) = rep {
                        emit!(i, rep, i + consumed);
                    }
                    i += consumed;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    changed
}

static HUE_GROUP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"--([A-Za-z0-9_-]+?)-(hue|saturation|lightness)(\s*:\s*)(\d+(?:\.\d+)?)(%?)").unwrap());

/// `--accent-hue: 342; --accent-saturation: 100%; --accent-lightness: 71%;` groups.
fn hue_groups(text: &str, m: &Mapper) -> (String, usize) {
    let mut groups: HashMap<&str, [Option<f32>; 3]> = HashMap::new();
    for c in HUE_GROUP.captures_iter(text) {
        let idx = match &c[2] {
            "hue" => 0,
            "saturation" => 1,
            _ => 2,
        };
        let v: f32 = c[4].parse().unwrap_or(0.0);
        groups.entry(c.get(1).unwrap().as_str()).or_default()[idx] = Some(v);
    }
    let mut new: HashMap<String, (f32, f32, f32)> = HashMap::new();
    for (k, v) in &groups {
        if let [Some(h), Some(s), Some(l)] = *v
            && let Some(c) = m.map(Rgb::from_hsl(h, s / 100.0, l / 100.0))
        {
            let (h, s, l) = c.hsl();
            new.insert(k.to_string(), (h, s * 100.0, l * 100.0));
        }
    }
    if new.is_empty() {
        return (text.to_string(), 0);
    }
    let n = new.len();
    let s = HUE_GROUP.replace_all(text, |c: &regex::Captures| match new.get(&c[1]) {
        Some(&(h, s, l)) => {
            let v = match &c[2] {
                "hue" => h,
                "saturation" => s,
                _ => l,
            };
            format!("--{}-{}{}{}{}", &c[1], &c[2], &c[3], fmt_num(v), &c[5])
        }
        None => c[0].to_string(),
    });
    (s.into_owned(), n)
}

/// Recolor a PNG. Returns `None` if no pixel changed (or it isn't decodable).
pub fn recolor_png(data: &[u8], m: &Mapper) -> Option<Vec<u8>> {
    if m.is_identity() {
        return None;
    }
    let img = image::load_from_memory_with_format(data, image::ImageFormat::Png).ok()?;
    let mut img = img.into_rgba8();
    let mut cache: HashMap<[u8; 3], Option<Rgb>> = HashMap::new();
    let mut changed = false;
    for px in img.pixels_mut() {
        if px[3] == 0 {
            continue;
        }
        let key = [px[0], px[1], px[2]];
        let r = *cache.entry(key).or_insert_with(|| m.map(Rgb::new(key[0], key[1], key[2])));
        if let Some(c) = r {
            px[0] = c.r;
            px[1] = c.g;
            px[2] = c.b;
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    );
    image::ImageEncoder::write_image(enc, img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blue() -> Palette {
        let mut p = Palette::original_pink();
        let src = p.clone();
        for &r in Role::ALL {
            let mut c = src[r].oklch();
            c.h = (c.h + 140.0) % 360.0;
            p[r] = c.to_rgb();
        }
        p
    }

    #[test]
    fn identity_is_noop() {
        let p = Palette::original_pink();
        let m = Mapper::new(&p, &p);
        let css = ".a { color: #ff6996; background: rgba(240, 98, 146, 0.3); }";
        assert_eq!(recolor(css, Syntax::Css, &m).0, css);
    }

    #[test]
    fn css_recolors_values_only() {
        let m = Mapper::new(&Palette::original_pink(), &blue());
        let css = "colorswatch#add-color-button { color: #FF6996; border: 1px solid alpha(#f06292, 0.3); \
                   background: rgba(240, 98, 146, 0.24); x: rgba(255, 255, 255, 0.7); }\n@define-color bg #21000f;\n\
                   .t { --accent-hsl: 342, 100%, 70.6%; --main: hsl(332, 100%, 6.3%); --a-hue: 342; --a-saturation: 100%; --a-lightness: 71%; }";
        let (out, n) = recolor(css, Syntax::Css, &m);
        assert!(out.starts_with("colorswatch#add-color-button {"), "{out}");
        assert!(!out.contains("#FF6996") && !out.contains("#f06292") && !out.contains("#21000f"), "{out}");
        assert!(out.contains("rgba(255, 255, 255, 0.7)"));
        assert!(out.contains(", 0.24)"));
        assert!(!out.contains("342, 100%, 70.6%"), "{out}");
        assert!(!out.contains("--a-hue: 342;"), "{out}");
        assert!(n >= 7, "{n}\n{out}");
    }

    #[test]
    fn xml_skips_refs() {
        let m = Mapper::new(&Palette::original_pink(), &blue());
        let svg = r##"<path fill="url(#abc)" style="fill:#ff6b8e;stroke:#21000f" href="#fad"/>"##;
        let out = recolor(svg, Syntax::Xml, &m).0;
        assert!(out.contains("url(#abc)") && out.contains("href=\"#fad\""));
        assert!(!out.contains("#ff6b8e"));
    }

    #[test]
    fn qt_argb() {
        let m = Mapper::new(&Palette::original_pink(), &blue());
        let out = recolor("a=#ff21000f, #80ffffff", Syntax::QtArgb, &m).0;
        assert!(out.starts_with("a=#ff") && !out.contains("21000f"), "{out}");
        assert!(out.contains("#80ffffff"));
    }
}
