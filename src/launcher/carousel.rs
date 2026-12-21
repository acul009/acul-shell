//! A bounded strip of launch targets around the selected search result.
use std::time::{Duration, Instant};

use iced::mouse::ScrollDelta;
use iced::widget::{
    button, column, container, image, mouse_area, pin, responsive, scrollable, space, stack, svg,
    text,
};
use iced::{Center, Element, Fill, border};

use super::{Icon, Message, State};
use crate::palette;

const DURATION: Duration = Duration::from_millis(180);

pub(super) struct Motion {
    start: Instant,
    from: f32,
    position: f32,
}

impl Motion {
    // Measure displacement from the new selection so wrapping still takes one step.
    pub(super) fn start(from: f32, now: Instant) -> Option<Self> {
        // Snap large wheel jumps so the logical target never leaves the strip.
        let distance = from.abs();
        (distance > f32::EPSILON && distance <= 2.).then_some(Self {
            start: now,
            from,
            position: from,
        })
    }

    pub(super) fn center(&self, now: Instant) -> f32 {
        let t = (now.saturating_duration_since(self.start).as_secs_f32() / DURATION.as_secs_f32())
            .min(1.);
        self.from * (1. - t).powi(3)
    }

    pub(super) fn advance(&mut self, now: Instant) -> bool {
        self.position = self.center(now);
        now.saturating_duration_since(self.start) >= DURATION
    }
}

/// Accumulate touchpad movement until it amounts to a whole selection step.
pub(super) fn scroll(remainder: &mut f32, delta: ScrollDelta) -> isize {
    let (x, y, unit) = match delta {
        ScrollDelta::Lines { x, y } => (x, y, 1.),
        ScrollDelta::Pixels { x, y } => (x, y, 60.),
    };
    let movement = if x.abs() > y.abs() { x } else { y };
    *remainder -= movement / unit;
    let steps = remainder.trunc();
    *remainder -= steps;
    steps as isize
}

fn slots(position: usize, offset: f32, count: usize) -> impl Iterator<Item = (usize, f32)> {
    let length = count.min(5) as isize;
    // Keep each result unique even when fewer than five apps match.
    let first = (offset + 1. - length as f32 / 2.).floor() as isize;
    let first = if count <= 2 {
        -(position as isize)
    } else {
        first.clamp(1 - length, 0)
    };
    (first..first + length).map(move |step| {
        let slot = (position as isize + step).rem_euclid(count as isize) as usize;
        (slot, step as f32 - offset)
    })
}

fn appearance(distance: f32) -> (f32, f32) {
    if distance <= 1. {
        (112. - distance * 40., 1. - distance * 0.2)
    } else if distance <= 2. {
        (72. - (distance - 1.) * 24., 0.8 - (distance - 1.) * 0.25)
    } else {
        let fade = (1. - (distance - 2.) * 4.).max(0.);
        (48., 0.55 * fade)
    }
}

pub(super) fn view(state: &State, position: usize) -> Element<'_, Message> {
    let entry = &state.tiles[state.visible[position]].entry;
    let offset = state.motion.as_ref().map_or(0., |motion| motion.position);
    let strip = responsive(move |size| {
        let pitch = (size.width / 5.).min(size.height).min(144.);
        let scale = pitch / 144.;
        let mut icons = stack![space().width(Fill).height(Fill)].clip(true);
        for (slot, distance) in slots(position, offset, state.visible.len()) {
            let index = state.visible[slot];
            let (diameter, opacity) = appearance(distance.abs());
            if opacity == 0. {
                continue;
            }
            let side = diameter * scale;
            let icon: Element<'_, Message> = match &state.tiles[index].icon {
                Icon::Svg(handle) => svg(handle.clone())
                    .width(side)
                    .height(side)
                    .opacity(opacity)
                    .into(),
                Icon::Raster(handle) => image(handle.clone())
                    .width(side)
                    .height(side)
                    .opacity(opacity)
                    .into(),
            };
            let selected = slot == position;
            let target = button(icon)
                .padding(10. * scale)
                .style(tile_style(selected))
                .on_press_maybe((!state.launching).then_some(Message::Launch(index)));
            let half = (side + 20. * scale) / 2.;
            let x = size.width / 2. + distance * pitch - half;
            icons = icons.push(pin(target).x(x).y(size.height / 2. - half));
        }
        mouse_area(icons).on_scroll(Message::Wheel).into()
    });
    layout(
        strip.into(),
        &entry.name,
        &entry.generic_name,
        format!("{} / {}", position + 1, state.visible.len()),
    )
}

fn tile_style(selected: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            text_color: theme.extended_palette().primary.weak.text,
            background: if selected {
                Some(theme.extended_palette().primary.weak.color.into())
            } else {
                hovered.then_some(palette::HOVER.into())
            },
            border: if selected {
                border::rounded(16).color(theme.palette().primary).width(2)
            } else if hovered {
                border::rounded(16).color(palette::EDGE).width(1)
            } else {
                border::rounded(16)
            },
            ..Default::default()
        }
    }
}

pub(super) fn calculation<'a>(query: &'a str, result: &'a str) -> Element<'a, Message> {
    let strip = responsive(move |size| {
        let width = (result.len() as f32 * 36. + 48.)
            .clamp(132., 760.)
            .min(size.width);
        let font_size = ((width - 32.) / (result.len() as f32 * 0.68)).clamp(20., 52.);
        let answer = text(result)
            .size(font_size)
            .width(Fill)
            .align_x(Center)
            .wrapping(text::Wrapping::Glyph);
        let tile = button(container(scrollable(answer).width(Fill)).center(Fill))
            .padding(12)
            .width(width)
            .height(132)
            .style(tile_style(true))
            .on_press(Message::Copy(result.to_owned()));
        container(tile).center(Fill).into()
    });
    layout(
        strip.into(),
        query,
        "Calculator",
        "Click to copy · Enter to copy and close".into(),
    )
}

fn layout<'a>(
    strip: Element<'a, Message>,
    title: &'a str,
    subtitle: &'a str,
    footer: String,
) -> Element<'a, Message> {
    let mut labels = column![
        text(title)
            .size(28)
            .width(Fill)
            .align_x(Center)
            .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(6);
    if !subtitle.is_empty() {
        labels = labels.push(
            text(subtitle)
                .size(16)
                .width(Fill)
                .align_x(Center)
                .color(palette::MUTED),
        );
    }
    let content = column![
        container(strip).width(Fill).height(160),
        scrollable(labels).width(Fill).height(72),
        text(footer).size(13).color(palette::MUTED),
    ]
    .align_x(Center)
    .spacing(14);
    container(content).center(Fill).into()
}

#[cfg(test)]
mod tests {
    use super::{DURATION, Motion, ScrollDelta, appearance, scroll, slots};
    use std::time::{Duration, Instant};

    #[test]
    fn reversal_continues_from_the_sampled_position() {
        let start = Instant::now();
        let middle = start + Duration::from_millis(60);
        let mut forward = Motion::start(-1., start).unwrap();
        assert!(!forward.advance(middle));
        assert!(forward.position > -1. && forward.position < 0.);
        let mut backward = Motion::start(forward.center(middle) + 1., middle).unwrap();
        assert_eq!(backward.position, forward.position + 1.);
        assert!(backward.advance(middle + DURATION));
        assert_eq!(backward.position, 0.);
    }

    #[test]
    fn interpolation_blends_icon_size_and_fades_out_at_the_edges() {
        assert_eq!(appearance(0.), (112., 1.));
        assert_eq!(appearance(0.5).0, 92.);
        assert_eq!(appearance(1.).0, 72.);
        assert_eq!(appearance(2.).0, 48.);
        assert_eq!(appearance(2.5).1, 0.);
        assert!(Motion::start(3., Instant::now()).is_none());
    }

    #[test]
    fn strip_bounds_the_number_of_icons_even_for_large_catalogs() {
        let strip = |position, count| {
            slots(position, 0., count)
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(0, 1), [0]);
        assert_eq!(strip(1, 2), [0, 1]);
        assert_eq!(strip(0, 3), [2, 0, 1]);
        assert_eq!(strip(0, 1000), [998, 999, 0, 1, 2]);
        assert_eq!(strip(999, 1000), [997, 998, 999, 0, 1]);
        assert!(slots(0, -1., 1000).eq(slots(999, 0., 1000)));
        assert!(slots(999, 1., 1000).eq(slots(0, 0., 1000)));
    }

    #[test]
    fn scrolling_accumulates_pixels_and_uses_the_dominant_axis() {
        let mut remainder = 0.;
        let pixels = ScrollDelta::Pixels { x: 0., y: -30. };
        assert_eq!(scroll(&mut remainder, pixels), 0);
        assert_eq!(scroll(&mut remainder, pixels), 1);
        assert_eq!(
            scroll(&mut remainder, ScrollDelta::Lines { x: 2., y: 1. }),
            -2
        );
    }
}
