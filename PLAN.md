# themechanger — implementation plan

A fast Rust TUI + CLI that generates a color palette (Material You / monet, custom or random)
and applies it system-wide while **keeping the layout of the themes you already use**.

## 1. What the survey of the current system found

| Target | Current state | How it gets themed |
|---|---|---|
| GTK 2/3/4 | `Graphite-pink-Dark` (hand-edited), in `~/.local/share/themes` **and** `~/.themes`; `~/.config/gtk-4.0/{gtk.css,gtk-dark.css,assets}` are nwg-look symlinks | Recolor the theme's CSS/rc/SVG/PNG into a new theme `ThemeChanger`, switch to it (gsettings, settings.ini, xsettingsd, gtkrc-2.0) |
| Adwaita / libadwaita | GTK4 CSS loaded through `~/.config/gtk-4.0/gtk.css` | Same CSS plus a block of libadwaita named colors (`@define-color accent_bg_color …`) and CSS variables (`--accent-bg-color …`); also sets `accent-color` in gsettings |
| Flatpak | global override `GTK_THEME=Graphite-pink-Dark`, `~/.themes:ro` | Rewrite `GTK_THEME` in every override file, add `xdg-config/gtk-3.0:ro` and `gtk-4.0:ro`. Real files go into `~/.config/gtk-4.0`, because a symlink pointing outside the sandbox doesn't resolve inside it |
| Kvantum + qt6ct | `Pink-Nord` (kvconfig + SVG) and a qt6ct custom palette (`style-colors.conf`, ARGB hex) | Recolor into a new Kvantum theme `ThemeChanger`. Kvantum's text colors are aligned to GTK (pink text instead of Nord white), and the qt6ct palette is generated from the palette roles |
| Steam | Adwaita-for-Steam with `custom.css` (CSS variables) | Recolor `custom.css` in `steamui/adwaita/` and in `~/.scripts/Adwaita-for-Steam/custom/` |
| Telegram | AyuGram **Flatpak** (can read `xdg-download`, `~/.themes`) | Build a `.tdesktop-theme` zip from walogram's MIT-licensed constants template and wal-style colors. Grant read access with an override and open it in the running AyuGram ("Keep changes") |
| Discord | Vesktop, `themes/uwuCord.css` (hsl() values, bare `H, S%, L%` triples, `--x-hue/-saturation/-lightness` groups) | Recolor in place; Vencord reloads it live |
| Neovim | catppuccin `custom_highlights` + lualine theme with hex literals | Recolor the Lua files in place, then reload running instances over their RPC sockets (`--remote-send`) |
| Kitty | `colors-kitty.conf` (fg/bg/cursor + 16 colors) | Generate it, then `SIGUSR1` makes kitty reload |
| Wallpaper | set by `swaybg -i <image>` (one image per output); `hyprpaper.conf` present | Read from the running swaybg/swww/hyprpaper/mpvpaper command line, falling back to hyprpaper.conf |

## 2. Core idea: the anchor recolor engine (keeps layouts intact)

The original files are never edited by hand. On the first run everything is backed up, and
the first backup becomes the **baseline**. Every apply re-renders from the baseline:

1. The baseline palette (your current pink: `bg #21000f`, `fg #ff6996`, `accent #f06292`, …)
   defines **anchors**, one per semantic role.
2. A format-aware scanner finds every color literal in a file: `#rgb/#rrggbb/#rrggbbaa`
   (ARGB for Qt), `rgb()/rgba()`, `hsl()/hsla()`, bare HSL triples and hue/sat/light variable
   groups. It is CSS-aware, so selectors like `#add-color-button` are left alone, and
   XML-aware, so `url(#id)` / `href="#id"` are left alone.
3. Each color is matched to its nearest anchor in OKLab, within a threshold. The difference
   from that anchor (ΔL, ΔC, Δh in OKLCH) is recorded, and the new color is the new role
   color + the same difference, gamut-mapped. Alpha and syntax are preserved.
   Neutral colors (black shadows, white overlays) stay as they are.
4. Applying the baseline palette therefore reproduces the original files byte for byte.
   Derived shades (`#330916`, `#44091a`, `hsl(332,100%,15.3%)`, …) follow automatically.

PNG assets go through the same mapping per unique pixel color (cached, parallel via rayon).

## 3. Palette model

The `Palette` holds named roles plus the 16 ANSI colors:
`bg, bg_dim, surface, surface_high, surface_highest, fg, fg_bright, fg_muted, accent,
accent_bright, accent_dim, accent_fg, secondary, tertiary, error, warning, success, info,
ansi[0..16]`, plus a `dark` flag. Palettes are stored as TOML in
`~/.config/themechanger/palettes/`. `current.toml` is the last applied palette.

## 4. Monet generation (`material-colors` crate, HCT)

- Sources: the current wallpaper, any image (quantized with Celebi and scored; the top seeds
  are offered), a key color, or a **background color** (hue and chroma of the neutral
  palette plus the background tone are pinned to it).
- Styles: TonalSpot, Vibrant, Expressive, Fidelity, Content, Rainbow, FruitSalad, Neutral,
  Monochrome.
- Knobs: dark/light, contrast, **chroma boost** (global chroma multiplier), **background
  saturation** (neutral palette chroma), **accent saturation** (primary/secondary/tertiary
  chroma), terminal harmonization.
- Roles are taken from tonal palettes at fixed tones. Semantic colors (error/warning/
  success/info) and ANSI colors are harmonized toward the primary hue.
- Random: a random seed plus random style and knobs.
- Manual edits: any role can be set with a hex value or nudged in OKLCH (L/C/h) from the TUI
  or with `themechanger set`.

## 5. Backup & restore

`~/.local/share/themechanger/backups/<timestamp>/` holds a copy of every target file (with
symlinks preserved) and a `manifest.toml` that also stores the gsettings values and which
paths did not exist. `themechanger restore [id]` puts everything back, after saving the current
state as another backup. The first backup is the baseline.
Telegram's active theme lives inside the encrypted `tdata` and cannot be backed up; you
switch back from Telegram's own settings.

## 6. Interfaces

CLI (`clap`):
```
themechanger                      # TUI
themechanger generate --from wallpaper|image <p>|color <hex>|bg <hex> [--style ..] [--light]
             [--contrast x] [--chroma-boost x] [--bg-sat x] [--accent-sat x] [--save name] [--apply]
themechanger random [--apply] [--save name]
themechanger apply [name|file.toml] [--only gtk,kitty] [--skip telegram]
themechanger set <name> role=#hex ...        themechanger show [name]   themechanger list
themechanger backup | restore [id] | backups | targets
```

TUI (`ratatui` + `crossterm`, truecolor) has four tabs: **Generate** (source, style, knobs,
live regeneration), **Edit** (per-role editing), **Palettes** (saved and original),
**Targets** (toggle targets, apply log, backup/restore). A live **preview pane** shows a
mock desktop app, swatches, terminal colors, and a code sample.

## 7. Performance

- Release profile with LTO and codegen-units=1. No runtime interpreters; external tools are
  only used to signal apps (`gsettings`, `nvim --server`, `kill`).
- Targets are applied in parallel (rayon), and PNG assets are recolored in parallel.
- Wallpaper quantization runs on a 128px thumbnail; the results are cached per path+mtime.

## 8. Implementation order

1. color.rs (parse/format/OKLab/OKLCH), palette.rs (roles, TOML, built-in baseline)
2. recolor.rs (scanner + anchor mapping + PNG), with round-trip tests against the real files
3. backup.rs, config.rs (auto-detect on first run)
4. targets: kitty, gtk(+adwaita), flatpak, kvantum+qt6ct, steam, vesktop, nvim, telegram
5. monet.rs + wallpaper.rs + random
6. CLI, then TUI
7. Verify: build in release, run a backup, check that the baseline renders byte-identical,
   apply a test palette and check the files, then restore the pink original
