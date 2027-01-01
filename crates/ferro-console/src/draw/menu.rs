//! The row of menus and the open menu.

use super::*;

impl Pen<'_, '_> {
    /// Draws the names of the menus and returns where they are.
    pub(super) fn draw_menu_row(&mut self, app: &App, area: Rect) -> Vec<Rect> {
        let c = self.colours;
        let open = app.menu.as_ref().map(|menu| menu.menu);
        let mut places = Vec::new();
        self.frame.render_widget(Block::new().style(Style::new().bg(c.panel).fg(c.ink)), area);
        // Wide terminals have air between the names, small ones must show them all.
        let names: usize = MENUS.iter().map(|(letter, rest, _, _)| letter.len() + rest.len()).sum();
        let side = if names + MENUS.len() * 6 + 4 <= usize::from(area.width) { 3 } else { 1 };
        let mut x = area.x;
        for (index, (letter, rest, _, _)) in MENUS.iter().enumerate() {
            let columns = (letter.len() + rest.len() + 2 * side) as u16;
            let place = Rect { x, width: columns, ..area }.intersection(area);
            let chosen = open == Some(index);
            let style = match chosen {
                true => Style::new().bg(c.pick).fg(c.on_pick),
                false => Style::new(),
            }
            .add_modifier(Modifier::BOLD);
            // The letters light up only when they can be used.
            let first = match open.is_some() {
                true => Style::new().fg(c.hot).add_modifier(Modifier::UNDERLINED),
                false => Style::new(),
            };
            let space = " ".repeat(side);
            let line = vec![
                Span::raw(space.clone()),
                Span::styled(*letter, first),
                Span::raw(*rest),
                Span::raw(space),
            ];
            self.draw_line(Line::from(line).style(style), place);
            self.hits.push((place, Hit::Menu(index)));
            places.push(place);
            x = x.saturating_add(columns);
        }
        let hint = Rect { x, width: area.right().saturating_sub(x), ..area };
        // Dark like the numbers in the row of keys, so that it reads as a key.
        let key = Span::styled(" F9 ", Style::new().bg(c.pick).fg(c.on_pick));
        self.draw_line(Line::from(key).right_aligned(), hint);
        places
    }

    pub(super) fn draw_open_menu(&mut self, app: &App, buttons: &[Rect], y: u16) {
        let c = self.colours;
        let Some(open) = &app.menu else { return };
        let entries = app.menu_rows(open.menu);
        let plain = |name: &str| clean(&name.replacen('_', "", 1));
        let columns = entries
            .iter()
            .map(|row| {
                width(&plain(&row.name)) + if row.key.is_empty() { 0 } else { width(&row.key) + 3 }
            })
            .max()
            .unwrap_or(0) as u16
            + 6;
        let lines = entries.len() + entries.iter().filter(|row| row.line).count();
        let screen = self.frame.area();
        let height = (lines as u16 + 2).min(screen.bottom().saturating_sub(y));
        let x = buttons.get(open.menu).map_or(0, |button| button.x);
        let area =
            Rect { x: x.min(screen.right().saturating_sub(columns)), y, width: columns, height };
        let area = area.intersection(screen);
        self.draw_sheet(area);
        let sheet = area;
        let inside = area.inner(Margin::new(1, 1));

        let mut all = Vec::new();
        for (index, row) in entries.iter().enumerate() {
            if row.line {
                all.push(None);
            }
            all.push(Some((index, row)));
        }
        let at = all.iter().position(|e| e.is_some_and(|(i, _)| i == open.row)).unwrap_or(0);
        let top = first_visible(at, all.len(), usize::from(inside.height));
        for (area, entry) in rows(inside).zip(all.into_iter().skip(top)) {
            let room = usize::from(area.width);
            let Some((index, row)) = entry else {
                let line = format!("├{}┤", "─".repeat(room));
                let area = Rect { x: sheet.x, width: sheet.width, ..area };
                self.draw_line(Line::styled(line, Style::new().fg(c.line)), area);
                continue;
            };
            let chosen = index == open.row;
            let mut style = Style::new().fg(if row.usable { c.ink } else { c.soft });
            if chosen {
                style = Style::new().bg(c.pick).fg(c.on_pick).add_modifier(Modifier::BOLD);
            }
            let mark = letter(&row.name).filter(|_| row.usable);
            let (before, after) = row.name.split_once('_').unwrap_or(("", &row.name));
            let after = clean(after);
            let size = after.chars().next().map_or(0, char::len_utf8);
            let (first, rest) = after.split_at(size);
            let hot = Style::new().fg(c.hot).add_modifier(Modifier::UNDERLINED | Modifier::BOLD);
            let used = width(before) + width(&after) + 3;
            let gap = room.saturating_sub(used + width(&row.key) + 1);
            let key = if chosen { Style::new() } else { Style::new().fg(c.soft) };
            let line = Line::from(vec![
                Span::raw(format!(" {} ", if row.on { self.tick } else { " " })),
                Span::raw(before),
                Span::styled(first, if mark.is_some() { hot } else { Style::new() }),
                Span::raw(rest),
                Span::raw(" ".repeat(gap)),
                Span::styled(row.key.as_str(), key),
                Span::raw(" "),
            ]);
            self.draw_line(line.style(style), area);
            self.hits.push((area, Hit::Entry(index)));
        }
    }
}
