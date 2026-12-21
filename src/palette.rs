//! Kanagawa Dragon colors shared by the shell surfaces.
use iced::{Color, Theme, color, theme};

pub const PANEL: Color = Color::from_rgb8(0x1d, 0x1c, 0x19);
pub const HOVER: Color = Color::from_rgb8(0x28, 0x27, 0x27);
pub const EDGE: Color = Color::from_rgb8(0x39, 0x38, 0x36);
pub const TEXT: Color = Color::from_rgb8(0xc5, 0xc9, 0xc5);
pub const MUTED: Color = Color::from_rgb8(0xa6, 0xa6, 0x9c);
pub const SAGE: Color = Color::from_rgb8(0x87, 0xa9, 0x87);
pub const ON_SAGE: Color = Color::from_rgb8(0x12, 0x12, 0x0f);
pub const ERROR: Color = Color::from_rgb8(0xc4, 0x74, 0x6e);

pub fn theme() -> Theme {
    Theme::custom(
        "Kanagawa Dragon",
        theme::Palette {
            background: PANEL,
            text: TEXT,
            primary: SAGE,
            success: SAGE,
            warning: color!(0xc4b28a),
            danger: ERROR,
        },
    )
}
