//! The colours of the app.

use ratatui::style::Color;

/// The colours of one kind of surface.
#[derive(Clone, Copy)]
pub(super) struct Colours {
    /// Behind everything else.
    pub chrome: Color,
    pub panel: Color,
    pub ink: Color,
    pub soft: Color,
    pub line: Color,
    /// Headings, letters of the menus and selected items.
    pub hot: Color,
    pub on_hot: Color,
    /// The row with the cursor.
    pub pick: Color,
    pub on_pick: Color,
    pub pick_idle: Color,
    pub folder: Color,
    pub bad: Color,
}

/// Blue panels, green bars and light questions: the order that two-panel file managers have had
/// for decades, in calmer colours with more contrast.
pub(super) struct Theme {
    pub files: Colours,
    pub menus: Colours,
    pub dialogs: Colours,
}

impl Theme {
    /// `exact` is for terminals that know every colour. The others get the nearest of 256.
    pub fn new(dark: bool, exact: bool) -> Self {
        let colours = |all: [u32; 12]| {
            let [
                chrome,
                panel,
                ink,
                soft,
                line,
                hot,
                on_hot,
                pick,
                on_pick,
                pick_idle,
                folder,
                bad,
            ] = all.map(|value| {
                let [_, r, g, b] = value.to_be_bytes();
                if exact { Color::Rgb(r, g, b) } else { Color::Indexed(nearest_index(r, g, b)) }
            });
            #[rustfmt::skip]
            let colours = Colours {
                chrome, panel, ink, soft, line, hot, on_hot, pick, on_pick, pick_idle, folder, bad,
            };
            colours
        };
        let [mut files, mut menus, dialogs] = match dark {
            false => [
                [
                    0x0c1a29, 0x143d68, 0xdce8f4, 0xa3bfda, 0x4d7aa8, 0xffc857, 0x10202f, 0x35c9b8,
                    0x06211e, 0x1f5288, 0xffffff, 0xff9d94,
                ],
                [
                    0x0f766e, 0x0f766e, 0xffffff, 0xb5dfda, 0x5fb0a7, 0xffd97a, 0x10202f, 0x0c1a29,
                    0xffffff, 0x0b5d57, 0xffffff, 0xffc9c4,
                ],
                [
                    0xe9eef2, 0xe9eef2, 0x14212e, 0x4d5e6b, 0x9fb0bc, 0x0f766e, 0xffffff, 0xbfe6e1,
                    0x14212e, 0xd3dce3, 0x14212e, 0xb3261e,
                ],
            ],
            true => [
                [
                    0x0b0e12, 0x151b22, 0xd5dde5, 0x8b9bab, 0x38444f, 0xf2bd52, 0x10151a, 0x2fae9f,
                    0x04100e, 0x232d37, 0xffffff, 0xff8a80,
                ],
                [
                    0x0f4f4a, 0x0f4f4a, 0xeaf4f3, 0x92bdb8, 0x3d7d77, 0xf6cd74, 0x10151a, 0x0b0e12,
                    0xffffff, 0x0b3d39, 0xffffff, 0xffb4ac,
                ],
                [
                    0x252f39, 0x252f39, 0xe4eaf0, 0xa0afbd, 0x53626f, 0x4fd1c1, 0x06211e, 0x1c5d57,
                    0xffffff, 0x33404c, 0xffffff, 0xff8a80,
                ],
            ],
        }
        .map(colours);
        if !exact && !dark {
            // The nearest to these blues is a green, so they are chosen by hand.
            (files.panel, files.pick_idle) = (Color::Indexed(24), Color::Indexed(31));
            (files.line, files.soft) = (Color::Indexed(74), Color::Indexed(153));
            (menus.chrome, menus.panel) = (Color::Indexed(29), Color::Indexed(29));
        }
        Self { files, menus, dialogs }
    }
}

/// The nearest colour of the cube and the greys that terminals with 256 colours have.
fn nearest_index(r: u8, g: u8, b: u8) -> u8 {
    let level = |i: u8| if i == 0 { 0 } else { 55 + 40 * i };
    let step = |v: u8| (0..6).min_by_key(|i| level(*i).abs_diff(v)).unwrap_or(0);
    let far = |x: [u8; 3]| -> u32 {
        x.iter().zip([r, g, b]).map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
    };
    let (x, y, z) = (step(r), step(g), step(b));
    let grey = (0..24).min_by_key(|i| far([8 + 10 * i; 3])).unwrap_or(0);
    if far([8 + 10 * grey; 3]) < far([level(x), level(y), level(z)]) {
        232 + grey
    } else {
        16 + 36 * x + 6 * y + z
    }
}
