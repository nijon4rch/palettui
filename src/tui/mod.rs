//! Interactive TUI: generate / edit / browse palettes with a live preview, apply, back up.

mod preview;

use crate::backup::Baseline;
use crate::color::Rgb;
use crate::config::Config;
use crate::monet::{self, MonetOptions, Source, Style as MStyle};
use crate::palette::{self, Palette, Role};
use crate::targets::{self, Target};
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, List, ListItem, ListState, Paragraph, Tabs, Wrap};
use ratatui::{DefaultTerminal, Frame};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Generate,
    Edit,
    Palettes,
    Targets,
}

const TABS: [Tab; 4] = [Tab::Generate, Tab::Edit, Tab::Palettes, Tab::Targets];

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Generate => "1 Generate",
            Tab::Edit => "2 Edit",
            Tab::Palettes => "3 Palettes",
            Tab::Targets => "4 Targets",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputKind {
    SourceValue,
    EditHex,
    SaveName,
}

struct Input {
    kind: InputKind,
    prompt: String,
    buf: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    RestoreBaseline,
    DeletePalette,
    Backup,
}

enum Msg {
    Applied(Vec<(String, bool, String)>, u128),
    Info(String),
    Error(String),
}

const GEN_FIELDS: usize = 10;

pub struct App {
    cfg: Config,
    tab: Tab,
    opts: MonetOptions,
    seeds: Vec<Rgb>,
    seed_err: Option<String>,
    work: Palette,
    edited: bool,
    gen_idx: usize,
    edit_idx: usize,
    /// Saved palettes (`None` = unreadable file); reloaded by `refresh_palettes`.
    palettes: Vec<(String, Option<Palette>)>,
    pal_state: ListState,
    /// The palette that is applied to the system.
    applied: Option<Palette>,
    /// Current wallpaper; finding it scans /proc, so it is not looked up while drawing.
    wallpaper: Option<PathBuf>,
    target_idx: usize,
    input: Option<Input>,
    confirm: Option<Confirm>,
    log: Vec<(bool, String)>,
    status: String,
    busy: Option<Receiver<Msg>>,
    spinner: usize,
    /// Quit as soon as the running background job is done.
    quit_pending: bool,
    quit: bool,
}

pub fn run(cfg: Config) -> Result<()> {
    let mut app = App::new(cfg);
    let mut term = ratatui::init();
    let res = app.main_loop(&mut term);
    ratatui::restore();
    res
}

fn tc(c: Rgb) -> Color {
    Color::Rgb(c.r, c.g, c.b)
}

impl App {
    fn new(cfg: Config) -> App {
        let current = targets::current_palette();
        let opts = current.as_ref().and_then(|p| p.generator.clone()).unwrap_or_default();
        let work = current.unwrap_or_else(palette::baseline);
        let mut app = App {
            cfg,
            tab: Tab::Generate,
            opts,
            seeds: vec![],
            seed_err: None,
            work,
            edited: false,
            gen_idx: 0,
            edit_idx: 0,
            palettes: vec![],
            pal_state: ListState::default(),
            applied: None,
            wallpaper: None,
            target_idx: 0,
            input: None,
            confirm: None,
            log: vec![],
            status: "Loaded current palette. ←/→ change values, a = apply, ? = help".into(),
            busy: None,
            spinner: 0,
            quit_pending: false,
            quit: false,
        };
        app.refresh_seeds();
        app.refresh_palettes();
        app
    }

    fn main_loop(&mut self, term: &mut DefaultTerminal) -> Result<()> {
        while !self.quit {
            term.draw(|f| self.draw(f))?;
            if event::poll(Duration::from_millis(if self.busy.is_some() { 80 } else { 500 }))?
                && let Event::Key(k) = event::read()?
                && k.kind != KeyEventKind::Release
            {
                self.on_key(k);
            }
            self.poll_busy();
        }
        Ok(())
    }

    fn poll_busy(&mut self) {
        let Some(rx) = &self.busy else { return };
        self.spinner += 1;
        let msg = match rx.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Msg::Error("the background job crashed".into())),
            Ok(m) => Some(m),
        };
        if let Some(m) = msg {
            self.busy = None;
            self.quit = self.quit_pending;
            self.refresh_palettes();
            match m {
                Msg::Applied(lines, ms) => {
                    let failed = lines.iter().filter(|l| !l.1).count();
                    self.log = lines.into_iter().map(|(t, ok, m)| (ok, format!("{t:<9} {m}"))).collect();
                    self.status = if failed == 0 {
                        format!("Applied in {ms}ms ✓")
                    } else {
                        format!("Applied in {ms}ms with {failed} failure(s) — see Targets tab")
                    };
                }
                Msg::Info(s) => self.status = s,
                Msg::Error(e) => self.status = format!("Error: {e}"),
            }
        }
    }

    // ---------------- state changes ----------------

    fn refresh_seeds(&mut self) {
        if self.opts.source == Source::Wallpaper {
            self.wallpaper = monet::source_image(&Source::Wallpaper);
        }
        match monet::seeds(&self.opts.source) {
            Ok(s) => {
                self.seeds = s;
                self.seed_err = None;
            }
            Err(e) => {
                self.seeds.clear();
                self.seed_err = Some(format!("{e:#}"));
            }
        }
        if self.opts.seed_index >= self.seeds.len() {
            self.opts.seed_index = 0;
        }
    }

    fn regenerate(&mut self) {
        if let Some(&seed) = self.seeds.get(self.opts.seed_index) {
            let name = std::mem::take(&mut self.work.name);
            self.work = monet::from_seed(seed, &self.opts);
            self.work.name = if self.edited { String::new() } else { name };
            if self.edited {
                self.status = "Regenerated (manual edits discarded)".into();
            }
            self.edited = false;
        } else if let Some(e) = &self.seed_err {
            self.status = format!("Cannot generate: {e}");
        }
    }

    fn refresh_palettes(&mut self) {
        let saved = palette::list_palettes().into_iter().filter(|n| n != "original");
        self.palettes = std::iter::once("original".to_string())
            .chain(saved)
            .map(|n| {
                let p = palette::resolve(&n).ok();
                (n, p)
            })
            .collect();
        self.applied = targets::current_palette();
        if self.pal_state.selected().is_none_or(|i| i >= self.palettes.len()) {
            self.pal_state.select(Some(0));
        }
    }

    fn selected_palette(&self) -> Option<&(String, Option<Palette>)> {
        self.palettes.get(self.pal_state.selected()?)
    }

    /// Never exit in the middle of writing theme files.
    fn request_quit(&mut self) {
        if self.busy.is_some() {
            self.quit_pending = true;
            self.status = "Finishing up before quitting… (Ctrl+C again to force)".into();
        } else {
            self.quit = true;
        }
    }

    /// Only one job may touch the theme files at a time.
    fn is_busy(&mut self) -> bool {
        if self.busy.is_some() {
            self.status = "Still working — try again in a moment".into();
        }
        self.busy.is_some()
    }

    fn start_apply(&mut self) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = channel();
        let cfg = self.cfg.clone();
        let p = self.work.clone();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let msg = match targets::apply(&cfg, &p, &[]) {
                Ok(reports) => Msg::Applied(
                    reports
                        .into_iter()
                        .map(|r| {
                            let ok = r.result.is_ok();
                            let m = match r.result {
                                Ok(m) => format!("{:>4}ms  {m}", r.millis),
                                Err(e) => format!("{:>4}ms  {e:#}", r.millis),
                            };
                            (r.target.id().to_string(), ok, m)
                        })
                        .collect(),
                    start.elapsed().as_millis(),
                ),
                Err(e) => Msg::Error(format!("{e:#}")),
            };
            let _ = tx.send(msg);
        });
        self.busy = Some(rx);
        self.status = "Applying…".into();
    }

    fn run_bg(&mut self, f: impl FnOnce() -> Result<String> + Send + 'static) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(match f() {
                Ok(s) => Msg::Info(s),
                Err(e) => Msg::Error(format!("{e:#}")),
            });
        });
        self.busy = Some(rx);
        self.status = "Working…".into();
    }

    // ---------------- input ----------------

    fn on_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('c') {
            self.quit |= self.quit_pending;
            self.request_quit();
            return;
        }
        if let Some(inp) = &mut self.input {
            match k.code {
                KeyCode::Esc => self.input = None,
                KeyCode::Enter => {
                    let inp = self.input.take().unwrap();
                    self.submit_input(inp.kind, inp.buf.trim().to_string());
                }
                KeyCode::Backspace => {
                    inp.buf.pop();
                }
                KeyCode::Char(c) if !ctrl => inp.buf.push(c),
                _ => {}
            }
            return;
        }
        if let Some(c) = self.confirm {
            if matches!(k.code, KeyCode::Char('y') | KeyCode::Char('Y')) {
                self.confirm = None;
                self.do_confirm(c);
            } else {
                self.confirm = None;
                self.status = "Cancelled".into();
            }
            return;
        }
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => self.request_quit(),
            KeyCode::Tab => self.cycle_tab(1),
            KeyCode::BackTab => self.cycle_tab(TABS.len() - 1),
            KeyCode::Char(d @ '1'..='4') => self.open_tab(TABS[(d as u8 - b'1') as usize]),
            KeyCode::Char('a') => self.start_apply(),
            KeyCode::Char('r') if self.tab != Tab::Targets => {
                let (seed, o) = monet::random_options();
                self.opts = o;
                self.refresh_seeds();
                self.work = monet::from_seed(seed, &self.opts);
                self.edited = false;
                self.status = format!("Random palette from {seed} ({})", self.opts.style.name());
            }
            KeyCode::Char('s') if self.tab != Tab::Targets => {
                self.input = Some(Input { kind: InputKind::SaveName, prompt: "Save palette as".into(), buf: self.work.name.clone() });
            }
            KeyCode::Char('?') => {
                self.status =
                    "Tab/1-4 tabs · ↑↓ select · ←→ adjust (Shift = bigger) · Enter edit · r random · s save · a apply · q quit".into()
            }
            _ => match self.tab {
                Tab::Generate => self.key_generate(k),
                Tab::Edit => self.key_edit(k),
                Tab::Palettes => self.key_palettes(k),
                Tab::Targets => self.key_targets(k),
            },
        }
    }

    fn cycle_tab(&mut self, by: usize) {
        let i = TABS.iter().position(|t| *t == self.tab).unwrap();
        self.open_tab(TABS[(i + by) % TABS.len()]);
    }

    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        if tab == Tab::Palettes {
            self.refresh_palettes();
        }
    }

    fn submit_input(&mut self, kind: InputKind, v: String) {
        match kind {
            InputKind::SourceValue => {
                self.opts.source = match &self.opts.source {
                    Source::Image(_) => Source::Image(v),
                    Source::Color(_) => Source::Color(v),
                    Source::Background(_) => Source::Background(v),
                    Source::Wallpaper => Source::Wallpaper,
                };
                self.refresh_seeds();
                self.regenerate();
            }
            InputKind::EditHex => match Rgb::parse(&v) {
                Some(c) => {
                    let key = self.work.entries()[self.edit_idx].0.clone();
                    let _ = self.work.set(&key, c);
                    self.edited = true;
                }
                None => self.status = format!("Not a color: {v}"),
            },
            InputKind::SaveName => {
                if let Err(e) = palette::validate_name(&v) {
                    self.status = format!("Not saved: {e}");
                    return;
                }
                self.work.name = v.clone();
                match self.work.save(&palette::palette_path(&v)) {
                    Ok(()) => self.status = format!("Saved '{v}'"),
                    Err(e) => self.status = format!("Save failed: {e}"),
                }
                self.refresh_palettes();
            }
        }
    }

    fn do_confirm(&mut self, c: Confirm) {
        match c {
            Confirm::RestoreBaseline => self.run_bg(|| {
                let (m, previous) = crate::backup::restore(None)?;
                Ok(format!("Restored original setup (backup {}); previous state saved as {}", m.id, previous.id))
            }),
            Confirm::Backup => {
                let cfg = self.cfg.clone();
                self.run_bg(move || {
                    let m = crate::backup::create(&cfg, "manual (tui)", Baseline::IfMissing)?;
                    Ok(format!("Backup {} created ({} paths)", m.id, m.paths.len()))
                })
            }
            Confirm::DeletePalette => {
                if let Some((n, _)) = self.selected_palette() {
                    self.status = match std::fs::remove_file(palette::palette_path(n)) {
                        Ok(()) => format!("Deleted '{n}'"),
                        Err(e) => format!("Deleting '{n}' failed: {e}"),
                    };
                    self.refresh_palettes();
                }
            }
        }
    }

    fn key_generate(&mut self, k: KeyEvent) {
        let big = k.modifiers.contains(KeyModifiers::SHIFT);
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.gen_idx = (self.gen_idx + GEN_FIELDS - 1) % GEN_FIELDS,
            KeyCode::Down | KeyCode::Char('j') => self.gen_idx = (self.gen_idx + 1) % GEN_FIELDS,
            KeyCode::Left | KeyCode::Char('h') => self.adjust(-1.0, big),
            KeyCode::Right | KeyCode::Char('l') => self.adjust(1.0, big),
            KeyCode::Enter => {
                if self.gen_idx <= 1 {
                    let (prompt, buf) = match &self.opts.source {
                        Source::Wallpaper => {
                            self.refresh_seeds();
                            self.regenerate();
                            return;
                        }
                        Source::Image(p) => ("Image path", p.clone()),
                        Source::Color(c) => ("Key color (#rrggbb)", c.clone()),
                        Source::Background(c) => ("Background color (#rrggbb)", c.clone()),
                    };
                    self.input = Some(Input { kind: InputKind::SourceValue, prompt: prompt.into(), buf });
                } else {
                    self.regenerate();
                }
            }
            KeyCode::Char('g') => {
                self.refresh_seeds();
                self.regenerate();
            }
            _ => {}
        }
    }

    fn adjust(&mut self, dir: f64, big: bool) {
        let m = if big { 5.0 } else { 1.0 };
        let o = &mut self.opts;
        let step = |v: f64, s: f64, lo: f64, hi: f64| (((v + dir * s * m) * 1000.0).round() / 1000.0).clamp(lo, hi);
        let mut reseed = false;
        match self.gen_idx {
            0 => {
                let cur = match o.source {
                    Source::Wallpaper => 0,
                    Source::Image(_) => 1,
                    Source::Color(_) => 2,
                    Source::Background(_) => 3,
                };
                let next = (cur + dir as i32).rem_euclid(4);
                let accent = self.work[Role::Accent].hex();
                let bg = self.work[Role::Bg].hex();
                let img = self.wallpaper.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                o.source = match next {
                    0 => Source::Wallpaper,
                    1 => Source::Image(img),
                    2 => Source::Color(accent),
                    _ => Source::Background(bg),
                };
                reseed = true;
            }
            1 => {
                // nudge the source color hue (color sources) — handy for exploring
                match &mut o.source {
                    Source::Color(c) | Source::Background(c) => {
                        if let Some(rgb) = Rgb::parse(c) {
                            *c = monet::nudge(rgb, 0.0, 0.0, (dir * 5.0 * m) as f32).hex();
                            reseed = true;
                        }
                    }
                    _ => {}
                }
            }
            2 => {
                if !self.seeds.is_empty() {
                    o.seed_index = ((o.seed_index as i32 + dir as i32).rem_euclid(self.seeds.len() as i32)) as usize;
                }
            }
            3 => {
                let i = MStyle::ALL.iter().position(|s| *s == o.style).unwrap_or(0) as i32;
                o.style = MStyle::ALL[(i + dir as i32).rem_euclid(MStyle::ALL.len() as i32) as usize];
            }
            4 => o.dark = !o.dark,
            5 => o.contrast = step(o.contrast, 0.1, -1.0, 1.0),
            6 => o.chroma_boost = step(o.chroma_boost, 0.05, 0.0, 3.0),
            7 => o.bg_saturation = step(o.bg_saturation, 0.25, 0.0, 12.0),
            8 => o.accent_saturation = step(o.accent_saturation, 0.05, 0.0, 3.0),
            _ => o.harmony = step(o.harmony, 0.05, 0.0, 1.0),
        }
        if reseed {
            self.refresh_seeds();
        }
        self.regenerate();
    }

    fn key_edit(&mut self, k: KeyEvent) {
        let n = self.work.entries().len();
        let big = k.modifiers.contains(KeyModifiers::SHIFT);
        let m = if big { 4.0 } else { 1.0 };
        let mut nudge = |dl: f32, dc: f32, dh: f32| {
            let (key, c) = self.work.entries()[self.edit_idx].clone();
            let _ = self.work.set(&key, monet::nudge(c, dl * m, dc * m, dh * m));
            self.edited = true;
        };
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.edit_idx = (self.edit_idx + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') => self.edit_idx = (self.edit_idx + 1) % n,
            KeyCode::Left | KeyCode::Char('h') => nudge(0.0, 0.0, -3.0),
            KeyCode::Right | KeyCode::Char('l') => nudge(0.0, 0.0, 3.0),
            KeyCode::Char('-') | KeyCode::Char('_') => nudge(-0.01, 0.0, 0.0),
            KeyCode::Char('+') | KeyCode::Char('=') => nudge(0.01, 0.0, 0.0),
            KeyCode::Char('[') | KeyCode::Char('{') => nudge(0.0, -0.005, 0.0),
            KeyCode::Char(']') | KeyCode::Char('}') => nudge(0.0, 0.005, 0.0),
            KeyCode::Char('d') => {
                self.work.dark = !self.work.dark;
                self.edited = true;
            }
            KeyCode::Enter => {
                let (key, c) = self.work.entries()[self.edit_idx].clone();
                self.input = Some(Input { kind: InputKind::EditHex, prompt: format!("{key} (#rrggbb)"), buf: c.hex() });
            }
            _ => {}
        }
    }

    fn key_palettes(&mut self, k: KeyEvent) {
        let n = self.palettes.len().max(1);
        let i = self.pal_state.selected().unwrap_or(0);
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.pal_state.select(Some((i + n - 1) % n)),
            KeyCode::Down | KeyCode::Char('j') => self.pal_state.select(Some((i + 1) % n)),
            KeyCode::Enter => {
                let Some((name, loaded)) = self.selected_palette() else { return };
                let Some(p) = loaded.clone() else {
                    self.status = format!("'{name}' cannot be read");
                    return;
                };
                self.status = format!("Loaded '{name}' — press a to apply");
                if let Some(g) = &p.generator {
                    self.opts = g.clone();
                    self.refresh_seeds();
                }
                self.work = p;
                self.edited = false;
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some((name, _)) = self.selected_palette().filter(|(n, _)| n != "original") {
                    self.status = format!("Delete palette '{name}'? (y/n)");
                    self.confirm = Some(Confirm::DeletePalette);
                }
            }
            _ => {}
        }
    }

    fn key_targets(&mut self, k: KeyEvent) {
        let n = Target::ALL.len();
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.target_idx = (self.target_idx + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') => self.target_idx = (self.target_idx + 1) % n,
            KeyCode::Char(' ') | KeyCode::Enter => {
                let t = Target::ALL[self.target_idx];
                let on = !t.enabled(&self.cfg);
                t.set_enabled(&mut self.cfg, on);
                if let Err(e) = self.cfg.save() {
                    self.status = format!("Saving config failed: {e}");
                }
            }
            KeyCode::Char('b') => {
                self.confirm = Some(Confirm::Backup);
                self.status = "Create a new backup of all theme files now? (y/n)".into();
            }
            KeyCode::Char('R') => {
                self.confirm = Some(Confirm::RestoreBaseline);
                self.status = "Restore your ORIGINAL themes from the baseline backup? (y/n)".into();
            }
            _ => {}
        }
    }

    // ---------------- drawing ----------------

    fn draw(&mut self, f: &mut Frame) {
        let p = match self.tab {
            Tab::Palettes => self.selected_palette().and_then(|(_, p)| p.as_ref()),
            _ => None,
        }
        .unwrap_or(&self.work)
        .clone();
        let ui = UiColors::from(&p);
        f.render_widget(Block::new().style(Style::new().bg(ui.bg).fg(ui.fg)), f.area());

        let [top, main, bottom] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1), Constraint::Length(1)]).areas(f.area());
        let titles: Vec<Line> = TABS.iter().map(|t| Line::from(format!(" {} ", t.title()))).collect();
        let sel = TABS.iter().position(|t| *t == self.tab).unwrap();
        let tabs = Tabs::new(titles)
            .select(sel)
            .style(Style::new().fg(ui.muted))
            .highlight_style(Style::new().fg(ui.accent_fg).bg(ui.accent).add_modifier(Modifier::BOLD))
            .divider("")
            .padding("", "");
        let [tabs_area, title_area] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(16)]).areas(top);
        f.render_widget(tabs, tabs_area);
        f.render_widget(Paragraph::new(Line::from(" themechanger ").style(Style::new().fg(ui.accent).bold())).right_aligned(), title_area);

        let [left, right] = Layout::horizontal([Constraint::Length(46), Constraint::Fill(1)]).areas(main);
        match self.tab {
            Tab::Generate => self.draw_generate(f, left, &ui),
            Tab::Edit => self.draw_edit(f, left, &ui),
            Tab::Palettes => self.draw_palettes(f, left, &ui),
            Tab::Targets => self.draw_targets(f, left, &ui),
        }
        preview::draw(f, right, &p);

        let spin = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let status = if self.busy.is_some() { format!("{} {}", spin[self.spinner % spin.len()], self.status) } else { self.status.clone() };
        let help = match self.tab {
            Tab::Generate => "↑↓ field ←→ adjust ⏎ edit g reload r random s save a apply",
            Tab::Edit => "↑↓ color ←→ hue +/- light [/] chroma ⏎ hex d dark/light",
            Tab::Palettes => "↑↓ select ⏎ load d delete a apply",
            Tab::Targets => "␣ toggle b backup R restore original a apply",
        };
        let [s_area, h_area] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(help.chars().count() as u16 + 1)]).areas(bottom);
        f.render_widget(Paragraph::new(status).style(Style::new().fg(ui.fg_bright).bg(ui.surface)), s_area);
        f.render_widget(Paragraph::new(help).style(Style::new().fg(ui.muted).bg(ui.surface)), h_area);

        if let Some(inp) = &self.input {
            let w = 60.min(f.area().width.saturating_sub(4));
            let area = Rect { x: (f.area().width - w) / 2, y: (f.area().height / 2).saturating_sub(2), width: w, height: 3 };
            let area = area.intersection(f.area());
            f.render_widget(Clear, area);
            let b = ui.block(&inp.prompt).border_style(Style::new().fg(ui.accent));
            f.render_widget(Paragraph::new(format!("{}▏", inp.buf)).block(b).style(Style::new().bg(ui.surface).fg(ui.fg_bright)), area);
        }
    }

    fn draw_generate(&self, f: &mut Frame, area: Rect, ui: &UiColors) {
        let o = &self.opts;
        let src_name = match o.source {
            Source::Wallpaper => "Wallpaper",
            Source::Image(_) => "Image",
            Source::Color(_) => "Key color",
            Source::Background(_) => "Background color",
        };
        let value = match &o.source {
            Source::Wallpaper => self.wallpaper.as_ref().map_or_else(|| "(not found)".into(), |p| crate::config::tilde(p)),
            Source::Image(p) => p.clone(),
            Source::Color(c) | Source::Background(c) => c.clone(),
        };
        let bar = |v: f64, lo: f64, hi: f64| {
            let n = (((v - lo) / (hi - lo)).clamp(0.0, 1.0) * 14.0).round() as usize;
            format!("{}{} {v:.2}", "━".repeat(n), "─".repeat(14 - n))
        };
        let rows: Vec<(&str, String)> = vec![
            ("Source", format!("◂ {src_name} ▸")),
            ("Value", value),
            ("Seed", String::new()),
            ("Style", format!("◂ {} ▸", o.style.name())),
            ("Mode", if o.dark { "◂ dark ▸".into() } else { "◂ light ▸".into() }),
            ("Contrast", bar(o.contrast, -1.0, 1.0)),
            ("Chroma boost", bar(o.chroma_boost, 0.0, 3.0)),
            ("BG saturation", bar(o.bg_saturation, 0.0, 12.0)),
            ("Accent saturation", bar(o.accent_saturation, 0.0, 3.0)),
            ("Harmony", bar(o.harmony, 0.0, 1.0)),
        ];
        let mut lines = vec![];
        for (i, (label, v)) in rows.iter().enumerate() {
            let selected = i == self.gen_idx;
            let ls = if selected { Style::new().fg(ui.accent_fg).bg(ui.accent).bold() } else { Style::new().fg(ui.muted) };
            let mut spans = vec![Span::styled(format!(" {label:<18}"), ls), Span::raw(" ")];
            if i == 2 {
                if self.seeds.is_empty() {
                    spans.push(Span::styled(self.seed_err.clone().unwrap_or_else(|| "—".into()), Style::new().fg(ui.error)));
                } else {
                    for (j, c) in self.seeds.iter().enumerate() {
                        let mark = if j == o.seed_index { "▲" } else { " " };
                        spans.push(Span::styled(format!("{mark} "), Style::new().fg(tc(*c)).bg(tc(*c)).add_modifier(Modifier::REVERSED)));
                        spans.push(Span::raw(" "));
                    }
                }
            } else {
                spans.push(Span::styled(v.clone(), Style::new().fg(if selected { ui.fg_bright } else { ui.fg })));
            }
            lines.push(Line::from(spans));
            lines.push(Line::raw(""));
        }
        if self.edited {
            lines.push(Line::styled(" ✎ palette has manual edits", Style::new().fg(ui.warning)));
        }
        lines.push(Line::styled(" Enter on Source/Value edits the path or color", Style::new().fg(ui.muted)));
        lines.push(Line::styled(" ←→ on Value rotates the color's hue", Style::new().fg(ui.muted)));
        f.render_widget(Paragraph::new(lines).block(ui.block("Monet generator")).wrap(Wrap { trim: false }), area);
    }

    fn draw_edit(&self, f: &mut Frame, area: Rect, ui: &UiColors) {
        let entries = self.work.entries();
        let items: Vec<ListItem> = entries
            .iter()
            .enumerate()
            .map(|(i, (k, c))| {
                let desc = Role::from_name(k)
                    .map(|r| r.description().to_string())
                    .unwrap_or_else(|| palette::ANSI_NAMES[k[5..].parse::<usize>().unwrap_or(0)].to_string());
                let sel = i == self.edit_idx;
                let st = if sel { Style::new().bg(ui.surface_high).fg(ui.fg_bright) } else { Style::new() };
                let l = c.oklch();
                ListItem::new(Line::from(vec![
                    Span::styled("    ", Style::new().bg(tc(*c))),
                    Span::styled(format!(" {k:<16}{c} "), st.bold()),
                    Span::styled(
                        if sel { format!("L{:.2} C{:.3} h{:.0}", l.l, l.c, l.h) } else { desc.chars().take(20).collect() },
                        st.fg(ui.muted),
                    ),
                ]))
            })
            .collect();
        let mut state = ListState::default().with_selected(Some(self.edit_idx));
        let title = format!(
            "Edit {} ({})",
            if self.work.name.is_empty() { "unsaved" } else { &self.work.name },
            if self.work.dark { "dark" } else { "light" }
        );
        f.render_stateful_widget(List::new(items).block(ui.block(&title)), area, &mut state);
    }

    fn draw_palettes(&mut self, f: &mut Frame, area: Rect, ui: &UiColors) {
        let items: Vec<ListItem> = self
            .palettes
            .iter()
            .map(|(n, p)| {
                let mut spans = vec![];
                let applied = p.as_ref().zip(self.applied.as_ref()).is_some_and(|(a, b)| a.same_colors(b));
                spans.push(Span::styled(if applied { " ● " } else { "   " }, Style::new().fg(ui.accent)));
                spans.push(Span::raw(format!("{n:<18}")));
                if let Some(p) = p {
                    for r in [Role::Bg, Role::Surface, Role::Fg, Role::Accent, Role::AccentBright, Role::Secondary, Role::Tertiary] {
                        spans.push(Span::styled("  ", Style::new().bg(tc(p[r]))));
                    }
                }
                ListItem::new(Line::from(spans))
            })
            .collect();
        let list = List::new(items)
            .block(ui.block("Palettes (● applied)"))
            .highlight_style(Style::new().bg(ui.surface_high).fg(ui.fg_bright).bold());
        f.render_stateful_widget(list, area, &mut self.pal_state);
    }

    fn draw_targets(&self, f: &mut Frame, area: Rect, ui: &UiColors) {
        let [list_area, log_area] = Layout::vertical([Constraint::Length(Target::ALL.len() as u16 + 5), Constraint::Fill(1)]).areas(area);
        let mut lines: Vec<Line> = Target::ALL
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let on = t.enabled(&self.cfg);
                let st = if i == self.target_idx { Style::new().bg(ui.surface_high).fg(ui.fg_bright) } else { Style::new() };
                Line::from(vec![
                    Span::styled(if on { " [x] " } else { " [ ] " }, st.fg(if on { ui.accent } else { ui.muted })),
                    Span::styled(format!("{:<34}", t.label()), st),
                ])
            })
            .collect();
        lines.push(Line::raw(""));
        let base = crate::backup::baseline_id().unwrap_or_else(|| "none yet (made on first apply)".into());
        lines.push(Line::styled(format!(" baseline backup: {base}"), Style::new().fg(ui.muted)));
        lines.push(Line::styled(format!(" config: {}", crate::config::tilde(&crate::config::config_path())), Style::new().fg(ui.muted)));
        f.render_widget(Paragraph::new(lines).block(ui.block("Targets")), list_area);

        let log: Vec<Line> = if self.log.is_empty() {
            vec![Line::styled(" Nothing applied yet in this session.", Style::new().fg(ui.muted))]
        } else {
            self.log
                .iter()
                .map(|(ok, m)| {
                    Line::from(vec![
                        Span::styled(if *ok { " ✓ " } else { " ✗ " }, Style::new().fg(if *ok { ui.success } else { ui.error })),
                        Span::raw(m.clone()),
                    ])
                })
                .collect()
        };
        f.render_widget(Paragraph::new(log).block(ui.block("Last apply")).wrap(Wrap { trim: false }), log_area);
    }
}

/// The TUI itself is drawn in the palette being previewed.
pub struct UiColors {
    pub bg: Color,
    pub surface: Color,
    pub surface_high: Color,
    pub border: Color,
    pub fg: Color,
    pub fg_bright: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub error: Color,
    pub warning: Color,
    pub success: Color,
}

impl UiColors {
    fn from(p: &Palette) -> UiColors {
        UiColors {
            bg: tc(p[Role::Bg]),
            surface: tc(p[Role::Surface]),
            surface_high: tc(p[Role::SurfaceHigh]),
            border: tc(p[Role::SurfaceHighest]),
            fg: tc(p[Role::Fg]),
            fg_bright: tc(p[Role::FgBright]),
            muted: tc(p[Role::FgMuted]),
            accent: tc(p[Role::Accent]),
            accent_fg: tc(p[Role::AccentFg]),
            error: tc(p[Role::Error]),
            warning: tc(p[Role::Warning]),
            success: tc(p[Role::Success]),
        }
    }

    fn block<'a>(&self, title: &'a str) -> Block<'a> {
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(self.border))
            .title(Span::styled(format!(" {title} "), Style::new().fg(self.accent).bold()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyEvent;

    fn key(app: &mut App, c: KeyCode) {
        app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    }

    #[test]
    fn dialog_fits_any_terminal_size() {
        let mut app = App::new(Config::default());
        app.input = Some(Input { kind: InputKind::EditHex, prompt: "x".into(), buf: "#fff".into() });
        for (w, h) in [(1, 1), (3, 2), (10, 3), (200, 5)] {
            ratatui::Terminal::new(TestBackend::new(w, h)).unwrap().draw(|f| app.draw(f)).unwrap();
        }
    }

    #[test]
    fn background_job_blocks_other_jobs_and_quitting() {
        let mut app = App::new(Config::default());
        let (tx, rx) = channel();
        app.busy = Some(rx);
        app.run_bg(|| panic!("must not start while another job is running"));
        key(&mut app, KeyCode::Char('a'));
        key(&mut app, KeyCode::Char('q'));
        app.poll_busy();
        assert!(!app.quit && app.quit_pending);
        tx.send(Msg::Info("done".into())).unwrap();
        app.poll_busy();
        assert!(app.quit);
    }

    #[test]
    fn crashed_job_does_not_hang_the_ui() {
        let mut app = App::new(Config::default());
        app.busy = Some(channel().1);
        app.poll_busy();
        assert!(app.busy.is_none() && app.status.starts_with("Error"));
    }

    #[test]
    fn ctrl_c_quits_from_a_dialog() {
        let mut app = App::new(Config::default());
        key(&mut app, KeyCode::Char('s'));
        assert!(app.input.is_some());
        app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.quit);
    }

    #[test]
    fn invalid_hex_is_reported() {
        let mut app = App::new(Config::default());
        let before = app.work.clone();
        app.submit_input(InputKind::EditHex, "é€".into());
        assert!(app.status.starts_with("Not a color") && app.work == before);
    }

    #[test]
    fn renders_all_tabs() {
        let mut app = App::new(Config::default());
        for (w, h) in [(150u16, 45u16), (80, 24), (40, 12)] {
            let mut term = ratatui::Terminal::new(TestBackend::new(w, h)).unwrap();
            for t in TABS {
                app.tab = t;
                term.draw(|f| app.draw(f)).unwrap();
            }
        }
        // exercise generator knobs, editor and random
        app.tab = Tab::Generate;
        for _ in 0..GEN_FIELDS {
            key(&mut app, KeyCode::Right);
            key(&mut app, KeyCode::Left);
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::Char('r'));
        app.tab = Tab::Edit;
        for c in [KeyCode::Down, KeyCode::Right, KeyCode::Char('+'), KeyCode::Char(']')] {
            key(&mut app, c);
        }
        assert!(app.edited);
        let mut term = ratatui::Terminal::new(TestBackend::new(150, 45)).unwrap();
        app.tab = Tab::Generate;
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        let text: String = (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>() + "\n")
            .collect();
        println!("{text}");
    }
}
