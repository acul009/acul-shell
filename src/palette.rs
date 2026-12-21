//! Kanagawa Dragon colors shared by the shell surfaces.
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

pub(crate) use extract::Scheme;

pub fn rgb([red, green, blue]: [u8; 3]) -> Color {
    Color::from_rgb8(red, green, blue)
}

/// Keep iced's derived palette with its source so views only clone the theme handle.
pub struct Presentation {
    scheme: Scheme,
    theme: Theme,
}

impl Default for Presentation {
    fn default() -> Self {
        Self::new(Scheme::default())
    }
}

impl Presentation {
    pub fn new(scheme: Scheme) -> Self {
        let theme = Theme::custom_with_fn(
            "Kanagawa Dragon",
            theme::Palette {
                background: PANEL,
                text: TEXT,
                primary: rgb(scheme.primary()),
                success: SAGE,
                warning: color!(0xc4b28a),
                danger: ERROR,
            },
            |palette| {
                let mut extended = theme::palette::Extended::generate(palette);
                extended.primary.base.text = rgb(scheme.foreground());
                extended.primary.weak = theme::palette::Pair {
                    color: rgb(scheme.tint()),
                    text: TEXT,
                };
                extended
            },
        );
        Self { scheme, theme }
    }

    pub fn theme(&self) -> Theme {
        self.theme.clone()
    }
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }
}

pub fn fallback() -> &'static Presentation {
    static DEFAULT: std::sync::LazyLock<Presentation> =
        std::sync::LazyLock::new(Presentation::default);
    &DEFAULT
}

#[cfg(test)]
mod tests {
    use super::{Presentation, Scheme, TEXT, rgb};

    #[test]
    fn iced_uses_the_validated_roles() {
        let scheme = Scheme::from_seed([210, 88, 85]);
        let theme = Presentation::new(scheme).theme();
        let primary = theme.extended_palette().primary;
        assert_eq!(primary.base.color, rgb(scheme.primary()));
        assert_eq!(primary.base.text, rgb(scheme.foreground()));
        assert_eq!(primary.weak.color, rgb(scheme.tint()));
        assert_eq!(primary.weak.text, TEXT);
    }
}
