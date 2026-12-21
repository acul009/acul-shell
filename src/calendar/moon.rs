//! Draw only the moving lunar terminator between cached layers.
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Cache, Geometry, Path, Stroke, gradient};
use iced::{Element, Event, Point, Rectangle, Renderer, Theme, color, mouse, window};

use super::Message;

const DURATION: Duration = Duration::from_millis(1800);
const CENTER: Point = Point::new(50., 50.);
const RADIUS: f32 = 45.;

pub(super) fn view(lunation: f64) -> Element<'static, Message> {
    iced::widget::canvas(Moon(lunation))
        .width(100)
        .height(100)
        .into()
}

struct Moon(f64);

#[derive(Default)]
struct State {
    start: Option<Instant>,
    phase: Option<f64>,
    disk: Cache,
    light: Cache,
    craters: Cache,
}

impl State {
    fn advance(&mut self, now: Instant, target: f64) -> bool {
        let start = *self.start.get_or_insert(now);
        let elapsed = now.saturating_duration_since(start);
        let t = (elapsed.as_secs_f64() / DURATION.as_secs_f64()).min(1.);
        // Sweep through two lunations, easing into the live phase.
        let phase = (target - 2. * (1. - t).powi(3)).rem_euclid(1.);
        if self.phase != Some(phase) {
            self.phase = Some(phase);
            self.light.clear();
        }
        elapsed < DURATION
    }
}

impl canvas::Program<Message> for Moon {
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
        state
            .advance(*now, self.0)
            .then(canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let disk = state.disk.draw(renderer, size, |frame| {
            let disk = Path::circle(CENTER, RADIUS);
            frame.fill(&disk, color!(0x46494b));
            frame.stroke(
                &disk,
                Stroke::default()
                    .with_width(1.5)
                    .with_color(color!(0xadad9d)),
            );
        });
        let light = state.light.draw(renderer, size, |frame| {
            let phase = state.phase.unwrap_or(self.0);
            let sunlight = gradient::Linear::new(Point::new(68., 22.), Point::new(24., 88.))
                .add_stop(0., color!(0xfff5da))
                .add_stop(1., color!(0xcfbf9c));
            frame.fill(&illuminated(phase), sunlight);
        });
        let craters = state.craters.draw(renderer, size, |frame| {
            for (x, y, r) in [
                (28., 38., 11.),
                (38., 50., 7.),
                (40., 21., 4.),
                (20., 53., 3.),
                (67., 31., 8.),
                (79., 40., 5.),
                (59., 76., 9.),
                (75., 66., 3.),
            ] {
                frame.fill(&Path::circle(Point::new(x, y), r), color!(0x29282b, 0.14));
            }
        });
        vec![disk, light, craters]
    }
}

// The visible edge is a semicircle. The terminator is the same curve
// compressed horizontally by the cosine of the lunar angle.
fn illuminated(phase: f64) -> Path {
    let side = if phase < 0.5 { RADIUS } else { -RADIUS };
    let shadow = side * (phase * std::f64::consts::TAU).cos() as f32;
    Path::new(|path| {
        path.move_to(Point::new(CENTER.x, CENTER.y - RADIUS));
        for (width, height) in [(side, RADIUS), (shadow, -RADIUS)] {
            // Cubic control distance for a quarter circle.
            let dx = width * 0.552_284_8;
            let dy = height * 0.552_284_8;
            let point = |x, y| Point::new(CENTER.x + x, CENTER.y + y);
            path.bezier_curve_to(point(dx, -height), point(width, -dy), point(width, 0.));
            path.bezier_curve_to(point(width, dy), point(dx, height), point(0., height));
        }
        path.close();
    })
}

#[cfg(test)]
mod tests {
    use super::{DURATION, Instant, State};

    #[test]
    fn opening_wraps_through_new_moon_then_stops_requesting_frames() {
        let mut state = State::default();
        let start = Instant::now();
        assert!(state.advance(start, 0.125));
        assert_eq!(state.phase, Some(0.125));
        assert!(state.advance(start + DURATION / 4, 0.125));
        assert_eq!(state.phase, Some(0.28125));
        assert!(state.advance(start + DURATION / 2, 0.125));
        assert_eq!(state.phase, Some(0.875));
        assert!(state.advance(start + DURATION * 3 / 4, 0.125));
        assert_eq!(state.phase, Some(0.09375));
        assert!(!state.advance(start + DURATION, 0.125));
        assert_eq!(state.phase, Some(0.125));
        assert!(!state.advance(start + DURATION * 2, 0.25));
        assert_eq!(state.phase, Some(0.25));
    }
}
