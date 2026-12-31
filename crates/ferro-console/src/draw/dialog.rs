//! Questions and forms.

use super::*;
use crate::input::Input;

/// The rows of a field that has as much room as it wants.
fn full_height(field: &Field) -> usize {
    match field {
        Field::List { rows, .. } | Field::Facts { rows, .. } => rows.len() * 2,
        Field::Table { rows, .. } => rows.len(),
        _ => 1,
    }
}

/// Lists shrink to `room`, so that the buttons always stay on the screen.
fn fit_heights(fields: &[Field], room: usize) -> Vec<usize> {
    let list_room = room.max(2) / 2 * 2;
    let fit = |height| if height > 1 { usize::min(height, list_room) } else { 1 };
    fields.iter().map(|field| fit(full_height(field))).collect()
}

/// Shares the buttons out to as many lines as they need.
fn share_out_buttons(names: &[String], room: usize) -> Vec<Vec<usize>> {
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0;
    for (index, name) in names.iter().enumerate() {
        if used + width(name) > room && used > 0 {
            lines.push(Vec::new());
            used = 0;
        }
        used += width(name) + 1;
        if let Some(line) = lines.last_mut() {
            line.push(index);
        }
    }
    lines
}

impl Pen<'_, '_> {
    pub(super) fn draw_dialog(&mut self, dialog: &Dialog) {
        let c = self.colours;
        let screen = self.frame.area();
        let names: Vec<String> =
            dialog.buttons.iter().map(|button| format!(" {} ", button.name)).collect();
        let button_columns: usize = names.iter().map(|name| width(name) + 1).sum();
        let columns = (button_columns + 5).max(66).min(usize::from(screen.width));
        let room = columns.saturating_sub(6);

        let head = self.format_dialog_head(dialog, room);
        let error = match dialog.error.as_str() {
            "" => Vec::new(),
            text => wrap(&clean(text), room),
        };
        let button_lines = 1 + button_columns / room.max(1);
        let is_list = |field: &&Field| full_height(field) > 1;
        let error_lines = if error.is_empty() { 0 } else { error.len() + 1 };
        // Every field needs at least one line.
        let fixed = head.len() + error_lines + 5 + button_lines + dialog.fields.len();
        let heights = fit_heights(&dialog.fields, usize::from(screen.height).saturating_sub(fixed));
        let shown_lists = dialog.fields.iter().filter(is_list).count();
        let mut total = head.len() + heights.iter().sum::<usize>() + shown_lists + button_lines + 3;
        total += usize::from(!dialog.fields.is_empty());
        total += error_lines;
        let (columns, total) = (columns as u16, (total as u16).min(screen.height));
        let area = Rect {
            x: (screen.width.saturating_sub(columns)) / 2,
            y: (screen.height.saturating_sub(total)) / 2,
            width: columns,
            height: total,
        };
        self.draw_sheet(area);
        let inside = area.inner(Margin::new(3, 1));
        let mut y = inside.y;
        let line_at = |y: u16| Rect { y, height: 1, ..inside }.intersection(inside);
        for line in head {
            self.draw_line(line, line_at(y));
            y += 1;
        }
        if !dialog.fields.is_empty() {
            y += 1;
        }
        let labels = dialog.fields.iter().map(|field| match field {
            Field::Text { name, .. } | Field::Choice { name, .. } => width(name) + 2,
            _ => 0,
        });
        let labels = labels.max().unwrap_or(0) as u16;
        for (index, (field, height)) in dialog.fields.iter().zip(heights).enumerate() {
            let area = Rect { y, height: height as u16, ..inside }.intersection(inside);
            self.draw_field(field, index, index == dialog.focus, area, labels);
            y += height as u16 + u16::from(height > 1);
        }
        for line in &error {
            y += u16::from(
                *line == error[0] && !matches!(dialog.fields.last(), Some(Field::List { .. })),
            );
            self.draw_line(Line::styled(line.as_str(), Style::new().fg(c.bad)), line_at(y));
            y += 1;
        }

        self.draw_buttons(dialog, &names, inside);
    }

    fn format_dialog_head(&self, dialog: &Dialog, room: usize) -> Vec<Line<'static>> {
        let title = wrap(&clean(&dialog.title), room).into_iter();
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let mut head: Vec<_> = title.map(|line| Line::styled(line, bold)).collect();
        if !dialog.text.is_empty() {
            // Line breaks in a text are wanted. Everything else that controls a terminal is not.
            let text: Vec<String> = dialog.text.split('\n').map(clean).collect();
            let soft = Style::new().fg(self.colours.soft);
            let lines = wrap(&text.join("\n"), room).into_iter();
            head.extend(lines.map(|line| Line::styled(line, soft)));
        }
        head
    }

    /// Draws the buttons at the bottom right.
    fn draw_buttons(&mut self, dialog: &Dialog, names: &[String], inside: Rect) {
        let lines = share_out_buttons(names, usize::from(inside.width));
        let first = inside.bottom().saturating_sub(lines.len() as u16);
        for (y, line) in (first..).zip(lines) {
            let columns: usize = line.iter().map(|index| width(&names[*index]) + 1).sum();
            let mut x = inside.right().saturating_sub((columns as u16).saturating_sub(1));
            for index in line {
                let columns = width(&names[index]) as u16;
                let place = Rect { x, y, width: columns, height: 1 }.intersection(inside);
                let is_focused = dialog.focused_button() == Some(index);
                let style = self.button_style(dialog.buttons[index].look, is_focused);
                self.draw_line(Line::styled(names[index].as_str(), style), place);
                self.hits.push((place, Hit::Dialog(dialog.fields.len() + index, None)));
                x += columns + 1;
            }
        }
    }

    fn button_style(&self, look: Look, is_focused: bool) -> Style {
        let c = self.colours;
        let marked = Modifier::BOLD | Modifier::UNDERLINED;
        match (look, is_focused) {
            (Look::Danger, true) => Style::new().bg(c.bad).fg(c.panel).add_modifier(marked),
            (_, true) => Style::new().bg(c.hot).fg(c.on_hot).add_modifier(marked),
            (Look::Danger, false) => Style::new().bg(c.pick_idle).fg(c.bad),
            (Look::Main, false) => Style::new().bg(c.pick).fg(c.ink),
            (Look::Plain, false) => Style::new().bg(c.pick_idle).fg(c.ink),
        }
    }

    /// Draws a field. The values begin after `labels` columns, so that they are in one line.
    fn draw_field(&mut self, field: &Field, index: usize, focused: bool, area: Rect, labels: u16) {
        let c = self.colours;
        let name_style = match focused {
            true => Style::new().fg(c.hot).add_modifier(Modifier::BOLD),
            false => Style::new().fg(c.ink),
        };
        let value = Rect { x: area.x + labels, width: area.width.saturating_sub(labels), ..area };
        match field {
            Field::Text { name, input, hint, secret } => {
                self.draw_line(Line::styled(name.as_str(), name_style), area);
                self.draw_text_value(input, hint, *secret, focused, value);
            }
            Field::Check { name, on } => {
                let mark = if *on { "[x] " } else { "[ ] " };
                self.draw_line(Line::styled(format!("{mark}{name}"), name_style), area);
            }
            Field::Choice { name, values, at } => {
                self.draw_line(Line::styled(name.as_str(), name_style), area);
                self.fill_area(value, self.field_colour(focused));
                let text = values.get(*at).map_or("", String::as_str);
                self.draw_line(Line::from(format!("◂ {} ▸", clean(text))), value);
            }
            Field::Table { rows, at } => return self.draw_table(rows, *at, area),
            Field::List { rows, at } => {
                let height = usize::from(area.height / 2).max(1);
                let top = first_visible(*at, rows.len(), height);
                return self.draw_remark_rows(rows, top, Some(*at), index, focused, area);
            }
            Field::Facts { rows, at } => {
                let height = usize::from(area.height / 2).max(1);
                let top = (*at).min(rows.len().saturating_sub(height));
                return self.draw_remark_rows(rows, top, None, index, focused, area);
            }
        }
        self.hits.push((area, Hit::Dialog(index, None)));
    }

    fn field_colour(&self, focused: bool) -> Color {
        if focused { self.colours.pick } else { self.colours.pick_idle }
    }

    fn fill_area(&mut self, area: Rect, colour: Color) {
        self.frame.render_widget(Block::new().style(Style::new().bg(colour)), area);
    }

    fn draw_text_value(
        &mut self,
        input: &Input,
        hint: &str,
        secret: bool,
        focused: bool,
        area: Rect,
    ) {
        self.fill_area(area, self.field_colour(focused));
        let inside = area.inner(Margin::new(1, 0));
        if input.is_empty() {
            self.draw_line(Line::styled(hint, Style::new().fg(self.colours.soft)), inside);
        }
        let (text, column) = input.view(usize::from(inside.width), secret);
        self.draw_line(Line::from(text), inside);
        if focused {
            self.place_cursor(inside.x + column, inside.y);
        }
    }

    /// Two columns, one line for each row.
    fn draw_table(&mut self, all: &[(String, String)], at: usize, area: Rect) {
        let hot = Style::new().fg(self.colours.hot);
        let height = usize::from(area.height);
        let keys = all.iter().map(|(key, _)| width(key)).max().unwrap_or(0);
        let gap = if keys > 0 { "   " } else { "" };
        let top = at.min(all.len().saturating_sub(height));
        for ((key, name), place) in all.iter().skip(top).zip(rows(area)) {
            let key = Span::styled(format!("{key:keys$}{gap}"), hot);
            self.draw_line(Line::from(vec![key, Span::raw(name.as_str())]), place);
        }
        if top + height < all.len() {
            let y = area.bottom().saturating_sub(1);
            let more = Line::from(Span::styled(" ↓ more", hot)).right_aligned();
            self.draw_line(more, Rect { y, height: 1, ..area });
        }
    }

    /// Rows with a name and a remark below it, from the row `top` on.
    fn draw_remark_rows(
        &mut self,
        all: &[(String, String)],
        top: usize,
        chosen: Option<usize>,
        index: usize,
        focused: bool,
        area: Rect,
    ) {
        let c = self.colours;
        let height = usize::from(area.height / 2).max(1);
        let room = usize::from(area.width).saturating_sub(3);
        let visible = all.iter().enumerate().skip(top).take(height);
        for (offset, (row, (name, remark))) in visible.enumerate() {
            let y = area.y + 2 * offset as u16;
            let place = Rect { y, height: 2, ..area }.intersection(area);
            let is_chosen = chosen == Some(row);
            if is_chosen {
                self.fill_area(place, self.field_colour(focused));
            }
            let mark = if is_chosen { "▌ " } else { "  " };
            let mut lines = rows(place);
            if let Some(area) = lines.next() {
                let mark = Span::styled(mark, Style::new().fg(c.hot));
                self.draw_line(
                    Line::from(vec![mark, Span::raw(shorten(&clean(name), room))]),
                    area,
                );
            }
            if let Some(area) = lines.next() {
                let remark = format!("  {}", shorten(&clean(remark), room));
                self.draw_line(Line::styled(remark, Style::new().fg(c.soft)), area);
            }
            self.hits.push((place, Hit::Dialog(index, Some(row))));
        }
        self.draw_scroll_marks(top > 0, top + height < all.len(), focused, area);
    }

    /// Arrows at the right edge show that there is more.
    fn draw_scroll_marks(&mut self, is_above: bool, is_below: bool, focused: bool, area: Rect) {
        let style = Style::new().fg(if focused { self.colours.hot } else { self.colours.soft });
        let edge = Rect { x: area.right().saturating_sub(1), width: 1, ..area };
        if is_above {
            let first = Rect { height: edge.height.min(1), ..edge };
            self.draw_line(Line::styled("↑", style), first);
        }
        if is_below {
            let last = Rect { y: edge.bottom().saturating_sub(1), height: 1, ..edge };
            self.draw_line(Line::styled("↓", style), last);
        }
    }
}
