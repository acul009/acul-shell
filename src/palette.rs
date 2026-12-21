//! Kanagawa Dragon colors shared by the shell surfaces.
#[cfg(test)]
pub(crate) mod extract;

use iced::{Color, Theme, color, theme};

pub const PANEL: Color = Color::from_rgb8(0x1d, 0x1c, 0x19);
pub const HOVER: Color = Color::from_rgb8(0x28, 0x27, 0x27);
pub const EDGE: Color = Color::from_rgb8(0x39, 0x38, 0x36);
pub const TEXT: Color = Color::from_rgb8(0xc5, 0xc9, 0xc5);
pub const MUTED: Color = Color::from_rgb8(0xa6, 0xa6, 0x9c);
pub const SAGE: Color = Color::from_rgb8(0x87, 0xa9, 0x87);
pub const ON_SAGE: Color = Color::from_rgb8(0x12, 0x12, 0x0f);
pub const ERROR: Color = Color::from_rgb8(0xc4, 0x74, 0x6e);

fn theme(primary: Color) -> Theme {
    Theme::custom(
        "Kanagawa Dragon",
        theme::Palette {
            background: PANEL,
            text: TEXT,
            primary,
            success: SAGE,
            warning: color!(0xc4b28a),
            danger: ERROR,
        },
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Sage,
    Arctic,
    Amber,
    Violet,
}

impl Accent {
    pub fn theme(self) -> Theme {
        static THEMES: std::sync::LazyLock<[Theme; 4]> = std::sync::LazyLock::new(|| {
            [SAGE, color!(0x7fb4ca), color!(0xc4a474), color!(0xa292b3)].map(theme)
        });
        THEMES[self as usize].clone()
    }
}
