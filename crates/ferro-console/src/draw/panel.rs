//! A folder panel: heading, table and the details below it.

use ferro_common::list::Entry;

use super::*;
use crate::panel::{Panel, Sort};

/// The widths of the columns. Narrow panels keep the names readable.
struct Columns {
    all: usize,
    name: usize,
    size: usize,
    time: usize,
}

impl Columns {
    fn new(width: u16, show_time: bool) -> Self {
        let all = usize::from(width);
        let time = if show_time && all >= 44 { 18 } else { 0 };
        let size = if all >= 24 { 9 } else { 0 };
        Self { all, name: all.saturating_sub(time + size + 3), size, time }
    }

    /// One line of the table. The lines between the columns run through the whole panel.
    fn line(&self, marks: [&'static str; 2], cells: [&str; 3], bar: Style) -> Line<'static> {
        let [name, size, time] = cells;
        let name = shorten(name, self.name);
        let gap = " ".repeat(self.name.saturating_sub(width(&name)));
        let mut spans: Vec<_> = marks.map(Span::raw).into();
        spans.push(Span::raw(format!("{name}{gap}")));
        for (text, columns) in [(size, self.size), (time, self.time)] {
            if columns > 0 {
                spans.push(Span::styled("│", bar));
                spans.push(Span::raw(format!("{text:>0$}", columns - 1)));
            }
        }
        spans.push(Span::raw(" "));
        Line::from(spans)
    }

    /// The line below the table, where the lines between the columns end.
    fn bottom_line(&self) -> String {
        let first = self.name + 2;
        let is_end =
            |x: usize| self.size > 0 && (x == first || (self.time > 0 && x == first + self.size));
        (0..self.all).map(|x| if is_end(x) { '┴' } else { '─' }).collect()
    }
}

/// Name, size and time of a row. Without an entry it leads to the folder above.
fn describe_row(entry: Option<&Entry>) -> [String; 3] {
    let Some(entry) = entry else { return ["..".into(), "Up".into(), String::new()] };
    let size = if !entry.has_size() { "Folder".to_string() } else { format::size(entry.size) };
    [describe_name(entry), size, entry.modified.map(format::time).unwrap_or_default()]
}

fn describe_name(entry: &Entry) -> String {
    match &entry.link {
        Some(link) => format!("{} → {}", clean(&entry.shown), clean(&link.to_string_lossy())),
        None => clean(&entry.shown),
    }
}

/// The marks before a name. They also help where colours are missing.
fn choose_marks(entry: Option<&Entry>, is_picked: bool) -> [&'static str; 2] {
    let kind = match entry {
        Some(entry) if entry.link.is_some() => "@",
        Some(entry) if !entry.folder => " ",
        _ => "/",
    };
    [if is_picked { "●" } else { " " }, kind]
}

/// Moves the list only if the cursor would not be visible.
fn scroll_to_cursor(panel: &mut Panel, height: u16) {
    panel.height = usize::from(height);
    let last_top = panel.rows().saturating_sub(panel.height);
    panel.top = panel.top.min(last_top).min(panel.cursor);
    let height = panel.height.max(1);
    if panel.cursor >= panel.top + height {
        panel.top = panel.cursor + 1 - height;
    }
}

impl Pen<'_, '_> {
    pub(super) fn draw_panel(&mut self, app: &mut App, index: usize, area: Rect) {
        let is_active = index == app.active;
        let show_time = app.options.show_time;
        let panel = &mut app.panels[index];
        self.hits.push((area, Hit::Panel(index)));

        let inside = self.draw_panel_frame(panel, is_active, area);
        let detail_height = if inside.height >= 9 { 1 } else { 0 };
        let [head, list, divider, detail] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(detail_height),
            Constraint::Length(detail_height),
        ])
        .areas(inside);

        let columns = Columns::new(inside.width, show_time);
        self.draw_headings(panel, &columns, head);
        scroll_to_cursor(panel, list.height);
        self.draw_rows(panel, &columns, (index, is_active), list);
        if detail.height > 0 {
            let line = Rect { x: area.x, width: area.width, ..divider };
            let text = Line::styled(format!("├{}┤", columns.bottom_line()), self.edge(is_active));
            self.draw_line(text, line);
            self.draw_detail(panel, detail);
        }
        if !panel.message.is_empty() || panel.entries.is_empty() {
            self.draw_message(panel, &columns, list);
        }
    }

    /// The style of the lines around a panel.
    fn edge(&self, is_active: bool) -> Style {
        Style::new().fg(if is_active { self.colours.soft } else { self.colours.line })
    }

    /// The border with path, count and free space. Returns the area inside.
    fn draw_panel_frame(&mut self, panel: &Panel, is_active: bool, area: Rect) -> Rect {
        let c = self.colours;
        let room = usize::from(area.width).saturating_sub(4);
        let path = clean(&ask::place_path(&panel.place));
        let title_style = match is_active {
            true => Style::new().bg(c.pick).fg(c.on_pick).add_modifier(Modifier::BOLD),
            false => Style::new().fg(c.soft),
        };
        let title = format!(" {} ", shorten(&path, room.saturating_sub(2)));
        let free = panel.free.map(|free| format!(" {} free ", format::size(free)));
        let count = match panel.filter() {
            "" => format!(" {} ", panel.describe_count()),
            filter => format!(" {} · only {} ", panel.describe_count(), clean(filter)),
        };
        let count_style = match &panel.jump {
            Some(_) => Style::new().bg(c.pick).fg(c.on_pick).add_modifier(Modifier::BOLD),
            None if panel.picked.is_empty() && panel.filter().is_empty() => Style::new().fg(c.soft),
            None => Style::new().fg(c.hot),
        };
        // While letters look for a name, the person must see them.
        let count = match &panel.jump {
            Some(jump) => format!(" {} ", shorten(&clean(&jump.describe()), room)),
            None => count,
        };
        let free = free.filter(|free| width(free) + width(&count) < room);
        let mut block = Block::bordered()
            .border_type(self.border)
            .border_style(self.edge(is_active))
            .style(Style::new().bg(c.panel).fg(c.ink))
            .title_top(Span::styled(title, title_style))
            .title_bottom(Span::styled(count, count_style));
        if let Some(free) = free {
            block = block.title_bottom(Line::styled(free, Style::new().fg(c.soft)).right_aligned());
        }
        let inside = block.inner(area);
        self.frame.render_widget(block, area);
        inside
    }

    /// The headings, with an arrow at the one that sorts.
    fn draw_headings(&mut self, panel: &Panel, columns: &Columns, area: Rect) {
        let headings = [(Sort::Name, "Name"), (Sort::Size, "Size"), (Sort::Modified, "Changed")];
        let [name, size, time] =
            headings.map(|(sort, name)| match (panel.sort == sort, panel.reverse) {
                (true, false) => format!("{name} ↑"),
                (true, true) => format!("{name} ↓"),
                _ => name.to_string(),
            });
        let bar = Style::new().fg(self.colours.line);
        let line = columns.line([" "; 2], [&name, &size, &time], bar);
        self.draw_line(line.style(Style::new().fg(self.colours.hot)), area);
    }

    fn draw_rows(
        &mut self,
        panel: &Panel,
        columns: &Columns,
        (index, is_active): (usize, bool),
        list: Rect,
    ) {
        let bar = Style::new().fg(self.colours.line);
        for (offset, area) in rows(list).enumerate() {
            let row = panel.top + offset;
            if row >= panel.rows() {
                self.draw_line(columns.line([" "; 2], [""; 3], bar), area);
                continue;
            }
            let entry = panel.entry(row);
            let is_picked = entry.is_some_and(|entry| panel.is_picked(entry));
            let has_cursor = row == panel.cursor;
            // On the cursor the lines have the colour of its text.
            let bar = if has_cursor && is_active { Style::new() } else { bar };
            let [name, size, time] = describe_row(entry);
            let line = columns.line(choose_marks(entry, is_picked), [&name, &size, &time], bar);
            let is_folder = entry.is_none_or(|entry| entry.folder);
            let mut style = self.row_style(is_folder, is_picked);
            if has_cursor {
                style = self.cursor_style(style, is_active);
            }
            self.draw_line(line.style(style), area);
            self.hits.push((area, Hit::Row(index, row)));
        }
    }

    fn row_style(&self, is_folder: bool, is_picked: bool) -> Style {
        match (is_picked, is_folder) {
            (true, _) => Style::new().fg(self.colours.hot).add_modifier(Modifier::BOLD),
            (_, true) => Style::new().fg(self.colours.folder).add_modifier(Modifier::BOLD),
            _ => Style::new(),
        }
    }

    fn cursor_style(&self, style: Style, is_active: bool) -> Style {
        match is_active {
            true => style.bg(self.colours.pick).fg(self.colours.on_pick),
            false => style.bg(self.colours.pick_idle),
        }
    }

    /// The whole name of the item with the cursor, because the table may cut it.
    fn draw_detail(&mut self, panel: &Panel, area: Rect) {
        if panel.rows() > 0 {
            let name = panel.entry(panel.cursor).map(describe_name);
            let above = if panel.place.parent().is_some() { "Folder above" } else { "Other disks" };
            let name = name.unwrap_or_else(|| above.into());
            let room = usize::from(area.width).saturating_sub(2);
            self.draw_line(Line::from(format!(" {}", shorten(&name, room))), area);
        }
    }

    /// Says why there are no rows.
    fn draw_message(&mut self, panel: &Panel, columns: &Columns, list: Rect) {
        let text = match panel.message.as_str() {
            "" => "This folder is empty.",
            text => text,
        };
        let area = Rect { y: list.y + 2, height: list.height.saturating_sub(2), ..list };
        let area = area.inner(Margin::new(2, 0));
        let area = Rect { width: area.width.min(columns.name as u16), ..area };
        let style = Style::new().fg(self.colours.soft);
        for (text, area) in wrap(text, usize::from(area.width)).iter().zip(rows(area)) {
            self.draw_line(Line::styled(clean(text), style), area);
        }
    }
}
