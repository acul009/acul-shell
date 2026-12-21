//! The heading and six Monday-first weeks slide in separate clipped canvases.
use std::cell::Cell;
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate, TimeDelta};
use iced::widget::canvas::{self, Cache, Frame, Geometry, Path, Text};
use iced::{
    Color, Element, Event, Fill, Point, Rectangle, Renderer, Size, Theme, alignment, mouse, window,
};

use super::{MONTHS, Message};
use crate::palette;

const SLIDE: Duration = Duration::from_millis(220);
const ROW: f32 = 34.;
pub(super) const ARROW_WIDTH: f32 = 32.;

pub(super) fn title(month: NaiveDate) -> Element<'static, Message> {
    iced::widget::canvas(Grid {
        month,
        part: Part::Title,
    })
    .width(Fill)
    .height(30)
    .into()
}

pub(super) fn view(month: NaiveDate, today: NaiveDate) -> Element<'static, Message> {
    iced::widget::canvas(Grid {
        month,
        part: Part::Days(today),
    })
    .width(Fill)
    .height(6. * ROW - 2.)
    .into()
}

pub(super) fn cell(month: NaiveDate, index: u32) -> Option<NaiveDate> {
    let offset = i64::from(index) - i64::from(month.weekday().num_days_from_monday());
    month.checked_add_signed(TimeDelta::days(offset))
}

struct Grid {
    month: NaiveDate,
    part: Part,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Title,
    Days(NaiveDate),
}

impl Part {
    // Both canvases get the same window redraw timestamp. Account for the
    // fixed arrows so each page moves the same distance.
    fn page_width(self, width: f32) -> f32 {
        match self {
            Self::Title => width + 2. * ARROW_WIDTH,
            Self::Days(_) => width,
        }
    }
}

#[derive(Default)]
struct State {
    shown: Option<NaiveDate>,
    slide: Option<Slide>,
    cache_key: Cell<Option<(Part, Color)>>,
    cache: Cache,
}

struct Slide {
    target: NaiveDate,
    start: Instant,
    progress: f32,
}

impl State {
    fn advance(&mut self, now: Instant, month: NaiveDate) -> bool {
        let shown = self.shown.get_or_insert(month);
        // Finish the active slide before taking the latest request. Key repeats
        // never build a backlog of intermediate months.
        if let Some(slide) = &mut self.slide {
            let elapsed = now.saturating_duration_since(slide.start);
            self.cache.clear();
            if elapsed < SLIDE {
                let t = elapsed.as_secs_f32() / SLIDE.as_secs_f32();
                slide.progress = t * t * (3. - 2. * t);
                return true;
            }
            *shown = slide.target;
            self.slide = None;
        }
        if *shown != month {
            self.slide = Some(Slide {
                target: month,
                start: now,
                progress: 0.,
            });
            return true;
        }
        false
    }
}

impl canvas::Program<Message> for Grid {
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
            .advance(*now, self.month)
            .then(canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let key = Some((self.part, theme.palette().primary));
        if state.cache_key.replace(key) != key {
            state.cache.clear();
        }
        vec![state.cache.draw(renderer, bounds.size(), |frame| {
            let shown = state.shown.unwrap_or(self.month);
            if let Some(slide) = &state.slide {
                let width = self.part.page_width(frame.width());
                let step = if slide.target > shown { width } else { -width };
                let x = (-slide.progress * step).round();
                self.page(frame, theme, shown, x);
                self.page(frame, theme, slide.target, x + step);
            } else {
                self.page(frame, theme, shown, 0.);
            }
        })]
    }
}

impl Grid {
    fn page(&self, frame: &mut Frame, theme: &Theme, month: NaiveDate, x: f32) {
        let Part::Days(today) = self.part else {
            frame.fill_text(Text {
                content: format!("{} {}", MONTHS[month.month0() as usize], month.year()),
                position: Point::new(frame.center().x + x, frame.center().y),
                color: palette::TEXT,
                size: 21.into(),
                align_x: iced::widget::text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
            return;
        };
        let column = frame.width() / 7.;
        for index in 0..42 {
            let Some(date) = cell(month, index) else {
                continue;
            };
            let center = Point::new(
                x + (index % 7) as f32 * column + column / 2.,
                16. + (index / 7) as f32 * ROW,
            );
            if center.x < -16. || center.x > frame.width() + 16. {
                continue;
            }
            let color = if date == today {
                let badge = Path::rounded_rectangle(
                    Point::new(center.x - 16., center.y - 16.),
                    Size::new(32., 32.),
                    9.into(),
                );
                frame.fill(&badge, theme.palette().primary);
                theme.extended_palette().primary.base.text
            } else if date.month() == month.month() {
                palette::TEXT
            } else {
                palette::MUTED.scale_alpha(0.65)
            };
            frame.fill_text(Text {
                content: date.day().to_string(),
                position: center,
                color,
                size: 14.into(),
                align_x: iced::widget::text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ARROW_WIDTH, Instant, NaiveDate, Part, SLIDE, State, cell};

    #[test]
    fn title_and_dates_move_the_same_distance_between_fixed_arrows() {
        let days = Part::Days(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
        for width in [260., 300.] {
            assert_eq!(
                Part::Title.page_width(width - 2. * ARROW_WIDTH),
                days.page_width(width)
            );
        }
    }

    #[test]
    fn short_month_still_fills_six_weeks() {
        let february = NaiveDate::from_ymd_opt(2021, 2, 1).unwrap();
        assert_eq!(cell(february, 0), Some(february));
        assert_eq!(cell(february, 41), NaiveDate::from_ymd_opt(2021, 3, 14));
        let january = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert_eq!(cell(january, 0), NaiveDate::from_ymd_opt(2025, 12, 29));
    }

    #[test]
    fn rapid_switches_settle_on_the_latest_month_and_stop_redrawing() {
        let mut state = State::default();
        let now = Instant::now();
        let month = |m| NaiveDate::from_ymd_opt(2026, m, 1).unwrap();
        assert!(!state.advance(now, month(4)));
        assert!(state.advance(now, month(5)));
        assert!(state.advance(now + SLIDE / 2, month(6)));
        assert_eq!(state.slide.as_ref().unwrap().progress, 0.5);
        assert!(state.advance(now + SLIDE, month(3)));
        assert_eq!(state.shown, Some(month(5)));
        assert_eq!(state.slide.as_ref().unwrap().target, month(3));
        assert!(!state.advance(now + SLIDE * 2, month(3)));
        assert_eq!(state.shown, Some(month(3)));
        assert!(state.slide.is_none());
    }
}
