//! Live preview: a mock desktop window, a terminal, a code sample and swatches.

use super::tc;
use crate::color::Rgb;
use crate::palette::{Palette, Role};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};

fn st(fg: Rgb, bg: Rgb) -> Style {
    Style::new().fg(tc(fg)).bg(tc(bg))
}

fn pad(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n >= w { s.chars().take(w).collect() } else { format!("{s}{}", " ".repeat(w - n)) }
}

pub fn draw(f: &mut Frame, area: Rect, p: &Palette) {
    use Role::*;
    let block =
        Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(tc(p[SurfaceHighest]))).title(Span::styled(
            format!(" Preview — {} ", if p.name.is_empty() { "unsaved" } else { &p.name }),
            Style::new().fg(tc(p[Accent])).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let [app_area, bottom, swatch_area] =
        Layout::vertical([Constraint::Length(14), Constraint::Fill(1), Constraint::Length(5)]).areas(inner);
    draw_app(f, app_area, p);
    let [term, code] = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(bottom);
    draw_terminal(f, term, p);
    draw_code(f, code, p);
    draw_swatches(f, swatch_area, p);
}

/// A GTK/libadwaita-ish application window.
fn draw_app(f: &mut Frame, area: Rect, p: &Palette) {
    use Role::*;
    let w = area.width as usize;
    if w < 30 || area.height < 6 {
        return;
    }
    let side_w = 18usize.min(w / 3);
    let main_w = w - side_w;
    let mut lines: Vec<Line> = vec![];

    // header bar
    let title = "Files — Documents";
    let left = format!(" ‹ › {}", pad("", 2));
    let buttons = " ─ □ ✕ ";
    let mid = w.saturating_sub(left.chars().count() + buttons.chars().count());
    let tpad = mid.saturating_sub(title.len()) / 2;
    lines.push(Line::from(vec![
        Span::styled(left, st(p[Fg], p[Bg])),
        Span::styled(pad(&format!("{}{title}", " ".repeat(tpad)), mid), st(p[FgBright], p[Bg]).add_modifier(Modifier::BOLD)),
        Span::styled(" ─ □ ", st(p[FgMuted], p[Bg])),
        Span::styled("✕ ", st(p[AccentFg], p[Accent])),
    ]));

    let sidebar = ["  Recent", "  Home", "  Documents", "  Downloads", "  Music", "  Pictures", "  Trash"];
    let content: Vec<Vec<Span>> = vec![
        vec![Span::styled(pad(" Settings", main_w), st(p[FgBright], p[Bg]).add_modifier(Modifier::BOLD))],
        vec![Span::styled(pad(" Main text uses the fg color, dim text is muted.", main_w), st(p[Fg], p[Bg]))],
        vec![
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" Search files…                ", st(p[FgMuted], p[Surface])),
            Span::styled(pad("", main_w.saturating_sub(31)), st(p[Fg], p[Bg])),
        ],
        vec![
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" Apply ", st(p[AccentFg], p[Accent]).add_modifier(Modifier::BOLD)),
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" Cancel ", st(p[Fg], p[SurfaceHigh])),
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" Delete ", st(p[Bg], p[Error])),
            Span::styled(pad("", main_w.saturating_sub(25)), st(p[Fg], p[Bg])),
        ],
        vec![
            Span::styled(" Dark mode  ", st(p[Fg], p[Bg])),
            Span::styled(" ●", st(p[FgBright], p[Accent])),
            Span::styled("   Notifications  ", st(p[Fg], p[Bg])),
            Span::styled("● ", st(p[FgMuted], p[SurfaceHighest])),
            Span::styled(pad("", main_w.saturating_sub(34)), st(p[Fg], p[Bg])),
        ],
        {
            let bw = main_w.saturating_sub(12).min(30);
            let fill = bw * 62 / 100;
            vec![
                Span::styled(" ", st(p[Fg], p[Bg])),
                Span::styled("━".repeat(fill), st(p[AccentBright], p[Bg])),
                Span::styled("━".repeat(bw - fill), st(p[SurfaceHighest], p[Bg])),
                Span::styled(pad(" 62%", main_w.saturating_sub(bw + 1)), st(p[FgMuted], p[Bg])),
            ]
        },
        vec![
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" ⚠ warning ", st(p[Bg], p[Warning])),
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" ✓ success ", st(p[Bg], p[Success])),
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" ℹ info ", st(p[Bg], p[Info])),
            Span::styled(pad("", main_w.saturating_sub(33)), st(p[Fg], p[Bg])),
        ],
        vec![
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(pad(" Card on a surface: secondary & tertiary", main_w.saturating_sub(2)), st(p[Fg], p[Surface])),
            Span::styled(" ", st(p[Fg], p[Bg])),
        ],
        vec![
            Span::styled(" ", st(p[Fg], p[Bg])),
            Span::styled(" ◆ secondary ", st(p[Secondary], p[Surface])),
            Span::styled(" ◆ tertiary ", st(p[Tertiary], p[Surface])),
            Span::styled(" link ", st(p[AccentBright], p[Surface]).add_modifier(Modifier::UNDERLINED)),
            Span::styled(pad("", main_w.saturating_sub(33)), st(p[Fg], p[Surface])),
            Span::styled(" ", st(p[Fg], p[Bg])),
        ],
    ];
    let rows = (area.height as usize).saturating_sub(1);
    for i in 0..rows {
        let mut spans = vec![];
        let (label, style) = match sidebar.get(i) {
            Some(s) if i == 2 => (pad(s, side_w), st(p[AccentFg], p[Accent]).add_modifier(Modifier::BOLD)),
            Some(s) if i == 3 => (pad(s, side_w), st(p[FgBright], p[SurfaceHigh])),
            Some(s) => (pad(s, side_w), st(p[Fg], p[Surface])),
            None => (pad("", side_w), st(p[Fg], p[Surface])),
        };
        spans.push(Span::styled(label, style));
        match content.get(i) {
            Some(c) => spans.extend(c.iter().cloned()),
            None => spans.push(Span::styled(pad("", main_w), st(p[Fg], p[Bg]))),
        }
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_terminal(f: &mut Frame, area: Rect, p: &Palette) {
    use Role::*;
    let a = |i: usize| p.ansi[i];
    let bg = p[Bg];
    let s = |c: Rgb| st(c, bg);
    let mut lines = vec![
        Line::from(vec![Span::styled("❯ ", s(a(2))), Span::styled("ls ", s(p[Fg])), Span::styled("-la", s(a(6)))]),
        Line::from(vec![Span::styled("drwxr-xr-x ", s(a(8))), Span::styled("src/", s(a(4)).add_modifier(Modifier::BOLD))]),
        Line::from(vec![Span::styled("-rwxr-xr-x ", s(a(8))), Span::styled("build.sh", s(a(2)).add_modifier(Modifier::BOLD))]),
        Line::from(vec![Span::styled("-rw-r--r-- ", s(a(8))), Span::styled("notes.md", s(a(7)))]),
        Line::from(vec![
            Span::styled("error: ", s(a(1)).add_modifier(Modifier::BOLD)),
            Span::styled("failed ", s(a(7))),
            Span::styled("warn", s(a(3))),
        ]),
        Line::from(vec![Span::styled("❯ ", s(a(5))), Span::styled("█", s(p[Fg]))]),
    ];
    let row = |r: std::ops::Range<usize>| Line::from(r.map(|i| Span::styled("   ", Style::new().bg(tc(a(i))))).collect::<Vec<_>>());
    lines.push(row(0..8));
    lines.push(row(8..16));
    let b = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(tc(p[SurfaceHighest])))
        .title(Span::styled(" kitty ", Style::new().fg(tc(p[FgMuted]))))
        .style(Style::new().bg(tc(bg)));
    f.render_widget(Paragraph::new(lines).block(b), area);
}

fn draw_code(f: &mut Frame, area: Rect, p: &Palette) {
    use Role::*;
    let bg = p[Bg];
    let s = |c: Rgb| st(c, bg);
    let kw = s(p[Accent]).add_modifier(Modifier::BOLD);
    let lines = vec![
        Line::from(Span::styled("// recolor everything", s(p[FgMuted]).add_modifier(Modifier::ITALIC))),
        Line::from(vec![
            Span::styled("fn ", kw),
            Span::styled("apply", s(p[Secondary])),
            Span::styled("(p: &", s(p[Fg])),
            Span::styled("Palette", s(p[Tertiary])),
            Span::styled(") {", s(p[Fg])),
        ]),
        Line::from(vec![
            Span::styled("  let ", kw),
            Span::styled("n", s(p[FgBright])),
            Span::styled(" = ", s(p[Fg])),
            Span::styled("42", s(p[Warning])),
            Span::styled(";", s(p[Fg])),
        ]),
        Line::from(vec![
            Span::styled("  println!", s(p[AccentBright])),
            Span::styled("(", s(p[Fg])),
            Span::styled("\"done {n}\"", s(p[Success])),
            Span::styled(");", s(p[Fg])),
        ]),
        Line::from(Span::styled("}", s(p[Fg]))),
        Line::from(vec![
            Span::styled(" NORMAL ", st(p[AccentFg], p[Accent]).add_modifier(Modifier::BOLD)),
            Span::styled(" main.rs ", st(p[Fg], p[Surface])),
        ]),
    ];
    let b = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(tc(p[SurfaceHighest])))
        .title(Span::styled(" nvim ", Style::new().fg(tc(p[FgMuted]))))
        .style(Style::new().bg(tc(bg)));
    f.render_widget(Paragraph::new(lines).block(b), area);
}

fn draw_swatches(f: &mut Frame, area: Rect, p: &Palette) {
    let roles = crate::palette::Role::ALL;
    let per_row = 9usize;
    let w = (area.width as usize / per_row).max(4);
    let mut lines = vec![];
    for chunk in roles.chunks(per_row) {
        lines.push(Line::from(chunk.iter().map(|r| Span::styled(pad("", w), Style::new().bg(tc(p[*r])))).collect::<Vec<_>>()));
        lines.push(Line::from(
            chunk
                .iter()
                .map(|r| {
                    let n = r.name().replace("surface_", "s_").replace("accent_", "a_");
                    Span::styled(pad(&n, w.saturating_sub(1)) + " ", Style::new().fg(tc(p[Role::FgMuted])))
                })
                .collect::<Vec<_>>(),
        ));
    }
    f.render_widget(Paragraph::new(lines), area);
}
