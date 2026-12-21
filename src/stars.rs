//! A fixed field of stars with a few slowly pulsing highlights.
use std::cell::Cell;
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Cache, Frame, Geometry, Path};
use iced::{Color, Element, Event, Fill, Point, Rectangle, Renderer, Theme, mouse, window};

use crate::{config::Stars, palette};

pub fn panel<'a, Message: 'static>(
    settings: Stars,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    use iced::widget::{container, stack};

    // Keep the 92% panel opacity while dimming the field behind controls.
    let surface = |alpha| {
        container::background(palette::PANEL.scale_alpha(alpha)).border(iced::border::rounded(14))
    };
    let controls = container(content).style(move |_| surface(0.6));
    let field = container(view(settings)).padding(8);
    container(stack![controls].push_under(field))
        .style(move |_| surface(0.8))
        .into()
}

const INTERVAL: Duration = Duration::from_millis(60);

// Keep the brighter stars away from the selected icon and its caption.
const STARS: [(f32, f32); 8] = [
    (0.075, 0.33),
    (0.238, 0.77),
    (0.307, 0.24),
    (0.632, 0.28),
    (0.877, 0.25),
    (0.936, 0.61),
    (0.764, 0.846),
    (0.116, 0.90),
];

pub fn view<Message: 'static>(settings: Stars) -> Element<'static, Message> {
    if !settings.enabled {
        return iced::widget::space().width(Fill).height(Fill).into();
    }
    iced::widget::canvas(Starfield(settings))
        .width(Fill)
        .height(Fill)
        .into()
}

struct Starfield(Stars);

#[derive(Default)]
struct State {
    start: Option<Instant>,
    elapsed: Duration,
    tint: Cell<Option<Color>>,
    field: Cache,
    highlights: Cache,
}

impl<Message> canvas::Program<Message> for Starfield {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let start = *state.start.get_or_insert(*now);
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= state.elapsed + INTERVAL {
            state.elapsed = elapsed;
            state.highlights.clear();
        }
        Some(canvas::Action::request_redraw_at(
            start + state.elapsed + INTERVAL,
        ))
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let tint = theme.palette().primary;
        if state.tint.replace(Some(tint)) != Some(tint) {
            state.field.clear();
            state.highlights.clear();
        }
        let field = state.field.draw(renderer, bounds.size(), |frame| {
            // Fixed seed keeps the layout stable across resizes and palette changes.
            let mut seed = 0x87a987_u32;
            let mut sample = || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as f32 / u32::MAX as f32
            };
            for _ in 0..68 {
                let x = 0.025 + sample() * 0.95;
                let y = 0.18 + sample() * 0.79;
                if (0.32..0.68).contains(&x) && y > 0.30 {
                    continue;
                }
                let center = Point::new(frame.width() * x, frame.height() * y);
                frame.fill(
                    &Path::circle(center, 0.65 + sample() * 0.8),
                    tint.scale_alpha(0.30 + sample() * 0.38),
                );
            }
        });
        let highlights = state.highlights.draw(renderer, bounds.size(), |frame| {
            let time = state.elapsed.as_secs_f32() * self.0.sparkle_frequency;
            for (index, (x, y)) in STARS.into_iter().enumerate() {
                let position = Point::new(frame.width() * x, frame.height() * y);
                let angle = time * (1.5 + 0.13 * index as f32) + 2.4 * index as f32;
                let pulse = (0.5 + 0.5 * angle.cos()).powf(2.0 * self.0.speed);
                sparkle(frame, position, tint, pulse);
            }
        });
        vec![field, highlights]
    }
}

fn sparkle(frame: &mut Frame, center: Point, tint: Color, pulse: f32) {
    let radius = 2.5 + 3.5 * pulse;
    let point = |x, y| Point::new(center.x + radius * x, center.y + radius * y);
    let star = Path::new(|path| {
        path.move_to(point(0., -1.));
        for (x, y) in [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)] {
            path.quadratic_curve_to(center, point(x, y));
        }
        path.close();
    });
    frame.fill(
        &Path::circle(center, radius * 1.4),
        tint.scale_alpha(0.10 * pulse),
    );
    frame.fill(&star, tint.scale_alpha(0.5 + 0.5 * pulse));
}
