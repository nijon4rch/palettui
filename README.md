# themechanger

A fast, system-wide color palette changer with a TUI and a CLI. It generates a palette
(Material You / monet, custom, or random) and recolors your **existing** themes with it,
keeping their layout.

Targets: GTK 2/3/4 + libadwaita, Flatpak, Kvantum + qt6ct, Steam (Adwaita-for-Steam),
Telegram/AyuGram, Discord (Vesktop/BetterDiscord), Neovim, Kitty.

## Install

```sh
cargo install --path .        # → ~/.cargo/bin/themechanger
```

## Use

```sh
themechanger                                  # TUI
themechanger generate --apply                 # monet palette from the current wallpaper
themechanger generate --image ~/pic.jpg --style vibrant --save pic
themechanger generate --color '#2a7fff' --bg-sat 4 --accent-sat 1.2 --chroma-boost 1.1 --apply
themechanger generate --bg '#120018' --apply  # palette built around a background color
themechanger random --apply
themechanger apply pic --skip telegram        # apply a saved palette
themechanger set pic accent=#ff0080 bg=#100010 --apply
themechanger show | list | seeds | targets
themechanger restore                          # back to your original pink setup
```

Styles: `tonal-spot vibrant expressive fidelity content rainbow fruit-salad neutral monochrome`.

### TUI keys

| | |
|---|---|
| `Tab` / `1`–`4` | Generate · Edit · Palettes · Targets |
| `↑↓` `←→` (Shift = bigger steps) | pick a field / change its value; the preview updates live |
| `Enter` | edit a path/hex (Generate, Edit), load (Palettes), toggle (Targets) |
| Edit tab | `←→` hue, `+`/`-` lightness, `[`/`]` chroma, `d` dark/light |
| `r` random · `s` save · `a` apply · `b` backup · `R` restore original · `q` quit | |

## How it works

On first run, everything is backed up to `~/.local/share/themechanger/backups/<id>` and
that first backup becomes the **baseline**. Each apply re-renders from the baseline: every
color literal (hex, `rgb()`, `hsl()`, bare HSL triples, hue/sat/light variable groups,
Qt ARGB) is matched to the nearest role of the original palette in OKLab, and its offset
from that role is carried over to the new palette. Applying the original palette
reproduces your files byte for byte.

- GTK → new theme `ThemeChanger` in `~/.local/share/themes` and `~/.themes`, plus real
  copies in `~/.config/gtk-4.0` and libadwaita color variables. Running apps reload.
- Kvantum → new theme `ThemeChanger`, with its text colors aligned to GTK
  (`kvantum.match_gtk`). The qt6ct palette is regenerated too.
- Flatpak → `GTK_THEME` and read-only `gtk-3.0/gtk-4.0` access in the overrides.
- Vesktop / Kitty / Neovim reload live. Steam needs a restart.
- Telegram: you have to confirm the generated theme once per apply ("Keep changes").

Configuration: `~/.config/themechanger/config.toml` (auto-detected; `themechanger detect`
re-detects it). Palettes: `~/.config/themechanger/palettes/*.toml`.

The Telegram color template comes from [walogram](https://codeberg.org/thirtysixpw/walogram)
(MIT, see `assets/telegram/LICENSE.walogram`).
