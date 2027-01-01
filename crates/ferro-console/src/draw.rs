//! Drawing the app.

mod dialog;
mod menu;
mod panel;
mod theme;

use ferro_common::ask::Look;
use ferro_common::bindings::Chord;
use ferro_common::menu::{MENUS, letter};
use ferro_common::{ask, format};
use ferro_core::Phase;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

use crate::app::{App, Hit, Running};
use crate::dialog::{Dialog, Field};
use crate::input::{clean, shorten, width};
use theme::{Colours, Theme};

/// The screen, and what was drawn where.
struct Pen<'a, 'b> {
    frame: &'a mut Frame<'b>,
    /// The ones of the surface that is drawn now.
    colours: Colours,
    border: BorderType,
    tick: &'static str,
    hits: Vec<(Rect, Hit)>,
}

/// What the terminal can show.
pub struct Abilities {
    /// Every colour, and not only the nearest of 256.
    pub exact_colours: bool,
    pub round_corners: bool,
    /// The sign for a setting that is on.
    pub tick: &'static str,
}

pub fn draw(frame: &mut Frame, app: &mut App, abilities: &Abilities) {
    let theme = Theme::new(app.is_dark(), abilities.exact_colours);
    let colours = theme.files;
    let border = if abilities.round_corners { BorderType::Rounded } else { BorderType::Plain };
    let mut pen = Pen { frame, colours, border, tick: abilities.tick, hits: Vec::new() };
    let area = pen.frame.area();
    pen.frame
        .render_widget(Block::new().style(Style::new().bg(colours.chrome).fg(colours.ink)), area);
    let jobs = app.jobs.iter().filter(|running| running.is_shown()).count().min(3) as u16;
    let [menus, panels, job_rows, note, line, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(jobs),
        Constraint::Length(u16::from(app.note().is_some())),
        Constraint::Length(1),
        Constraint::Length(u16::from(app.options.key_bar)),
    ])
    .areas(area);

    let share = [Constraint::Percentage(app.share), Constraint::Percentage(100 - app.share)];
    let halves: [Rect; 2] = match app.options.stacked {
        true => Layout::vertical(share).areas(panels),
        false => Layout::horizontal(share).areas(panels),
    };
    for (index, area) in halves.into_iter().enumerate() {
        pen.draw_panel(app, index, area);
    }
    let shown = app.jobs.iter_mut().filter(|running| running.is_shown()).take(3);
    for (running, area) in shown.zip(rows(job_rows)) {
        pen.draw_job(running, area);
    }
    if let Some(text) = app.note() {
        let text = format!(" {}", shorten(&clean(text), usize::from(note.width).saturating_sub(2)));
        let style = Style::new().fg(colours.hot);
        pen.frame.render_widget(Paragraph::new(text).style(style), note);
    }
    pen.draw_command_line(app, line);
    pen.colours = theme.menus;
    if app.options.key_bar {
        pen.draw_key_bar(app, keys, colours);
    }
    let buttons = pen.draw_menu_row(app, menus);
    if app.menu.is_some() {
        pen.draw_open_menu(app, &buttons, menus.bottom());
    } else if let Some(dialog) = app.dialogs.front() {
        pen.colours = theme.dialogs;
        pen.draw_dialog(dialog);
    }
    app.hits = pen.hits;
}

/// Every line of an area.
fn rows(area: Rect) -> impl Iterator<Item = Rect> {
    (area.y..area.bottom()).map(move |y| Rect { y, height: 1, ..area })
}

/// Breaks a text into lines.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            if !line.is_empty() && width(&line) + 1 + width(word) > columns {
                lines.push(std::mem::take(&mut line));
            } else if !line.is_empty() {
                line.push(' ');
            }
            // A path can be longer than a whole line.
            for c in word.chars() {
                if width(&line) + width(c.encode_utf8(&mut [0; 4])) > columns.max(2) {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}

/// The first of `height` visible lines of a list, so that the line `at` can be seen.
fn first_visible(at: usize, count: usize, height: usize) -> usize {
    at.saturating_sub(height / 2).min(count.saturating_sub(height))
}

impl Pen<'_, '_> {
    /// Text on one line. It is cut where the area ends.
    fn draw_line<'t>(&mut self, line: impl Into<Line<'t>>, area: Rect) {
        self.frame.render_widget(line.into(), area.intersection(self.frame.area()));
    }

    fn place_cursor(&mut self, x: u16, y: u16) {
        if self.frame.area().contains(Position::new(x, y)) {
            self.frame.set_cursor_position((x, y));
        }
    }

    /// A box above the rest, with a shadow like a sheet of paper.
    fn draw_sheet(&mut self, area: Rect) {
        let c = self.colours;
        let shadow = Rect { x: area.x + 2, y: area.y + 1, ..area };
        let shadow = shadow.intersection(self.frame.area());
        let dim = Style::new().bg(Color::Black).fg(Color::DarkGray);
        self.frame.buffer_mut().set_style(shadow, dim.remove_modifier(Modifier::BOLD));
        self.frame.render_widget(Clear, area);
        let block = Block::bordered()
            .border_type(self.border)
            .border_style(Style::new().fg(c.line))
            .style(Style::new().bg(c.panel).fg(c.ink));
        self.frame.render_widget(block, area);
    }

    // ----- Below the panels -----

    fn draw_job(&mut self, running: &mut Running, area: Rect) {
        let c = self.colours;
        let progress = running.job.progress();
        let (part, detail) = running.meter.measure(&progress);
        let about = &running.about;
        let title = format::describe_running_job(about.kind, &about.what, about.target.as_deref());
        let columns = usize::from(area.width);
        let bar_columns = (columns / 5).clamp(4, 24);
        let full = (part * bar_columns as f64).round() as usize;
        let room = columns.saturating_sub(bar_columns + 6 + width(&detail));
        let colour = if progress.phase == Phase::Running { c.hot } else { c.soft };
        self.draw_line(
            Line::from(vec![
                Span::raw(" "),
                Span::styled("━".repeat(full), Style::new().fg(colour)),
                Span::styled("━".repeat(bar_columns - full), Style::new().fg(c.line)),
                Span::raw(format!("  {}  ", shorten(&clean(&title), room))),
                Span::styled(detail, Style::new().fg(c.soft)),
            ]),
            area,
        );
        self.hits.push((area, Hit::Key(KeyCode::Char('p'), KeyModifiers::CONTROL)));
    }

    fn draw_command_line(&mut self, app: &mut App, area: Rect) {
        let c = self.colours;
        let place = &app.active_panel().place;
        let folder = ask::place_path(place);
        let prompt = format!(" {} $ ", shorten(&clean(&folder), usize::from(area.width) / 3));
        let used = width(&prompt) as u16;
        let room = area.width.saturating_sub(used + 1);
        self.draw_line(
            Span::styled(prompt, Style::new().fg(c.pick).add_modifier(Modifier::BOLD)),
            area,
        );
        let rest = Rect { x: area.x + used, width: room, ..area };
        if app.line.is_empty() {
            let hint = "cd folder, or any command";
            // One place further right, so that the cursor does not hide a letter.
            let rest = Rect { x: rest.x + 1, ..rest };
            self.draw_line(Line::styled(hint, Style::new().fg(c.soft)), rest);
        } else {
            let (text, _) = app.line.view(usize::from(room), false);
            self.draw_line(Line::from(text), rest);
        }
        let is_jumping = app.active_panel().jump.is_some();
        if app.dialogs.is_empty() && app.menu.is_none() && !is_jumping {
            let column = app.line.view(usize::from(room), false).1;
            self.place_cursor(rest.x + column, area.y);
        }
    }

    /// F1 to F10 in ten equal parts. A key without a job has no name.
    fn draw_key_bar(&mut self, app: &App, area: Rect, around: Colours) {
        const COUNT: usize = 10;
        let c = self.colours;
        let columns = usize::from(area.width);
        for index in 0..COUNT {
            let key = Chord::new(&format!("F{}", index + 1), false, false, false);
            let name = match index {
                8 => "Menus",
                _ => key.and_then(|key| app.bindings.short_name(&key)).unwrap_or(""),
            };
            let [x, end] = [index, index + 1].map(|index| (index * columns / COUNT) as u16);
            let place = Rect { x: area.x + x, width: end - x, ..area };
            let number = format!("{:>2}", index + 1);
            let name_room = usize::from(place.width).saturating_sub(2);
            // With 80 columns a longer name needs the gap too. The colours still part them.
            let gap = if width(name) < name_room { " " } else { "" };
            let label = format!("{gap}{}", shorten(name, name_room - gap.len()));
            let label = format!("{label:<name_room$}");
            let line = vec![
                Span::styled(number, Style::new().fg(around.ink).bg(around.chrome)),
                Span::styled(label, Style::new().fg(c.ink).bg(c.panel)),
            ];
            self.draw_line(Line::from(line), place);
            if !name.is_empty() {
                let code = KeyCode::F(index as u8 + 1);
                self.hits.push((place, Hit::Key(code, KeyModifiers::NONE)));
            }
        }
    }
}

/// The title of the terminal window.
pub fn window_title(app: &mut App) -> String {
    clean(&format!("Ferro: {}", ask::target_name(&app.active_panel().place)))
}
