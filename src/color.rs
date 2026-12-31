//! Color primitives: sRGB <-> OKLab/OKLCH, hex parsing/formatting, gamut mapping.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl fmt::Debug for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.hex())
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.hex())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    /// degrees 0..360
    pub h: f32,
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

#[inline]
fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    #[cfg(test)]
    pub const WHITE: Rgb = Rgb::new(255, 255, 255);

    /// Parse `#rgb`, `#rrggbb` or `#rrggbbaa` (alpha is dropped); the `#` is optional.
    pub fn parse(s: &str) -> Option<Rgb> {
        let s = s.trim();
        let s = s.strip_prefix('#').unwrap_or(s);
        // also guarantees that the byte slicing below stays on char boundaries
        if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = |i: usize, n: usize| u8::from_str_radix(&s[i..i + n], 16).ok();
        match s.len() {
            3 => {
                let r = v(0, 1)?;
                let g = v(1, 1)?;
                let b = v(2, 1)?;
                Some(Rgb::new(r * 17, g * 17, b * 17))
            }
            6 | 8 => Some(Rgb::new(v(0, 2)?, v(2, 2)?, v(4, 2)?)),
            _ => None,
        }
    }

    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn hex_upper(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn to_f32(self) -> [f32; 3] {
        [self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0]
    }

    pub fn from_f32(c: [f32; 3]) -> Rgb {
        let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgb::new(q(c[0]), q(c[1]), q(c[2]))
    }

    pub fn oklab(self) -> Oklab {
        let [r, g, b] = self.to_f32().map(srgb_to_linear);
        let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
        let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
        let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
        let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
        Oklab {
            l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        }
    }

    pub fn oklch(self) -> Oklch {
        self.oklab().lch()
    }

    /// HSL: h in degrees, s and l in 0..=1
    pub fn hsl(self) -> (f32, f32, f32) {
        let [r, g, b] = self.to_f32();
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        if (max - min).abs() < 1e-6 {
            return (0.0, 0.0, l);
        }
        let d = max - min;
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s, l)
    }

    pub fn from_hsl(h: f32, s: f32, l: f32) -> Rgb {
        let h = h.rem_euclid(360.0) / 360.0;
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        if s == 0.0 {
            return Rgb::from_f32([l, l, l]);
        }
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        let hue = |mut t: f32| {
            if t < 0.0 {
                t += 1.0
            }
            if t > 1.0 {
                t -= 1.0
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        Rgb::from_f32([hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)])
    }

    /// Relative luminance (WCAG).
    #[cfg(test)]
    pub fn luminance(self) -> f32 {
        let [r, g, b] = self.to_f32().map(srgb_to_linear);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    #[cfg(test)]
    pub fn contrast(self, other: Rgb) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let a = self.oklab();
        let b = other.oklab();
        Oklab { l: a.l + (b.l - a.l) * t, a: a.a + (b.a - a.a) * t, b: a.b + (b.b - a.b) * t }.to_rgb()
    }

    pub fn is_dark(self) -> bool {
        self.oklab().l < 0.6
    }
}

impl Oklab {
    pub fn lch(self) -> Oklch {
        let c = (self.a * self.a + self.b * self.b).sqrt();
        let h = self.b.atan2(self.a).to_degrees().rem_euclid(360.0);
        Oklch { l: self.l, c, h }
    }

    pub fn dist(self, o: Oklab) -> f32 {
        let (dl, da, db) = (self.l - o.l, self.a - o.a, self.b - o.b);
        (dl * dl + da * da + db * db).sqrt()
    }

    /// Linear sRGB without clamping.
    fn to_linear(self) -> [f32; 3] {
        let l = self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b;
        let m = self.l - 0.105_561_346 * self.a - 0.063_854_17 * self.b;
        let s = self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b;
        let (l, m, s) = (l * l * l, m * m * m, s * s * s);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    }

    pub fn to_rgb(self) -> Rgb {
        Rgb::from_f32(self.to_linear().map(linear_to_srgb))
    }
}

impl Oklch {
    pub fn new(l: f32, c: f32, h: f32) -> Self {
        Self { l, c, h }
    }

    pub fn lab(self) -> Oklab {
        let h = self.h.to_radians();
        Oklab { l: self.l, a: self.c * h.cos(), b: self.c * h.sin() }
    }

    fn in_gamut(self) -> bool {
        let e = 1e-4;
        self.lab().to_linear().iter().all(|&v| v >= -e && v <= 1.0 + e)
    }

    /// Map into sRGB by reducing chroma (keeps lightness and hue).
    pub fn to_rgb(self) -> Rgb {
        let mut c = Oklch { l: self.l.clamp(0.0, 1.0), c: self.c.max(0.0), h: self.h.rem_euclid(360.0) };
        if c.in_gamut() {
            return c.lab().to_rgb();
        }
        let (mut lo, mut hi) = (0.0f32, c.c);
        for _ in 0..16 {
            let mid = (lo + hi) / 2.0;
            c.c = mid;
            if c.in_gamut() { lo = mid } else { hi = mid }
        }
        c.c = lo;
        c.lab().to_rgb()
    }
}

/// Shortest signed hue difference b - a in degrees (-180..180).
pub fn hue_diff(a: f32, b: f32) -> f32 {
    let d = (b - a).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for c in [Rgb::new(0x21, 0, 0x0f), Rgb::new(255, 0x69, 0x96), Rgb::WHITE, Rgb::BLACK, Rgb::new(12, 200, 99)] {
            assert_eq!(c.oklab().to_rgb(), c);
            assert_eq!(c.oklch().to_rgb(), c);
            let (h, s, l) = c.hsl();
            assert_eq!(Rgb::from_hsl(h, s, l), c);
        }
    }

    #[test]
    fn parse() {
        assert_eq!(Rgb::parse("#fff"), Some(Rgb::WHITE));
        assert_eq!(Rgb::parse("F06292"), Some(Rgb::new(0xf0, 0x62, 0x92)));
        assert_eq!(Rgb::parse("#f0629280"), Some(Rgb::new(0xf0, 0x62, 0x92)));
    }

    #[test]
    fn parse_rejects_garbage_without_panicking() {
        for s in ["", "#", "é€", "日本", "€", "+f+f+f", "##ffffff", "#ffff", "ggg", "-1-1-1"] {
            assert_eq!(Rgb::parse(s), None, "{s:?}");
        }
    }
}
