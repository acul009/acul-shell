//! German month calendar for the clock popup.
use std::time::Instant;

use chrono::{Datelike, Months, NaiveDate};
use iced::keyboard::key::Named;
use iced::widget::{button, column, container, row, svg, text};
use iced::{Center, Element, Fill, border};

use crate::{palette, sky};

const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
pub const WEEKDAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];

/// The displayed month always starts on day one, even when opened on the 31st.
pub struct State {
    month: NaiveDate,
    today: NaiveDate,
    reveal: Option<Reveal>,
}

struct Reveal {
    start: Instant,
    height: f32,
    moon: svg::Handle,
}

#[derive(Clone, Copy, Debug)]
pub enum Message {
    Previous,
    Next,
    Today,
}

pub fn key(key: Named) -> Option<Message> {
    match key {
        Named::ArrowLeft | Named::PageUp => Some(Message::Previous),
        Named::ArrowRight | Named::PageDown => Some(Message::Next),
        Named::Home => Some(Message::Today),
        _ => None,
    }
}

fn first(date: NaiveDate) -> NaiveDate {
    date.with_day(1).expect("every month has a first day")
}

impl State {
    pub fn new(today: NaiveDate) -> Self {
        Self {
            month: first(today),
            today,
            reveal: None,
        }
    }

    pub fn open(&mut self, now: Instant, sky: &sky::Today) {
        self.reveal = Some(Reveal {
            start: now,
            height: 1.,
            moon: sky.calendar_moon(0.),
        });
    }

    pub fn animating(&self) -> bool {
        self.reveal.is_some()
    }

    pub fn tick(&mut self, now: Instant, sky: &sky::Today) {
        let Some(reveal) = &mut self.reveal else {
            return;
        };
        let elapsed = now.saturating_duration_since(reveal.start).as_secs_f32();
        if elapsed >= 0.4 {
            self.reveal = None;
            return;
        }
        let t = (elapsed / 0.18).min(1.);
        reveal.height = (600. * (1. - (1. - t).powi(3))).max(1.);
        reveal.moon = sky.calendar_moon(elapsed / 0.4);
    }

    /// Follow midnight only when the user is viewing the current month.
    pub fn refresh(&mut self, today: NaiveDate) {
        if self.month == first(self.today) {
            self.month = first(today);
        }
        self.today = today;
    }

    pub fn update(&mut self, message: Message) {
        self.month = match message {
            Message::Previous => self.month.checked_sub_months(Months::new(1)),
            Message::Next => self.month.checked_add_months(Months::new(1)),
            Message::Today => Some(first(self.today)),
        }
        .unwrap_or(self.month);
    }

    fn cell(&self, index: u32) -> Option<NaiveDate> {
        let offset = self.month.weekday().num_days_from_monday();
        self.month.with_day(index.checked_sub(offset)? + 1)
    }

    pub fn view(&self, sky: &sky::Today) -> Element<'_, Message> {
        let (max_height, moon) = match &self.reveal {
            Some(reveal) => (reveal.height, reveal.moon.clone()),
            None => (f32::INFINITY, sky.calendar_moon(1.)),
        };
        let title = format!(
            "{} {}",
            MONTHS[self.month.month0() as usize],
            self.month.year()
        );
        let header = row![
            button(text("‹").size(21).center().width(Fill))
                .width(32)
                .padding(2)
                .style(button::subtle)
                .on_press(Message::Previous),
            text(title).size(21).width(Fill).center(),
            button(text("›").size(21).center().width(Fill))
                .width(32)
                .padding(2)
                .style(button::subtle)
                .on_press(Message::Next),
        ]
        .align_y(Center);
        let labels = row(WEEKDAYS.iter().map(|day| {
            text(*day)
                .size(13)
                .color(palette::MUTED)
                .width(Fill)
                .center()
                .into()
        }));
        let mut weeks = column![].spacing(2);
        for week in 0..6 {
            if week > 0 && self.cell(week * 7).is_none() {
                break;
            }
            weeks = weeks.push(row((0..7).map(|day| {
                let date = self.cell(week * 7 + day);
                let label = date.map(|date| date.day().to_string()).unwrap_or_default();
                let mut cell = container(text(label).size(14)).center(32);
                if date == Some(self.today) {
                    cell = cell.style(|theme: &iced::Theme| {
                        container::background(theme.palette().primary)
                            .color(palette::ON_SAGE)
                            .border(border::rounded(9))
                    });
                }
                container(cell).center_x(Fill).into()
            })));
        }
        let today = button(text("Heute").size(14).width(Fill).center())
            .width(Fill)
            .style(button::subtle)
            .on_press(Message::Today);
        let mut content = column![
            svg(moon).width(100).height(100),
            text(format!("Heute · {}", sky.name()))
                .size(15)
                .color(palette::MUTED),
            header,
            labels,
            weeks,
        ]
        .spacing(10)
        .align_x(Center);
        if let Some(events) = sky.sun() {
            let solar: Element<'_, Message> = match events {
                sky::Events::Times { rise, set } => row![
                    solar_time("Sonnenaufgang", rise),
                    solar_time("Sonnenuntergang", set)
                ]
                .width(Fill)
                .into(),
                sky::Events::PolarDay => text("Polartag").size(14).into(),
                sky::Events::PolarNight => text("Polarnacht").size(14).into(),
            };
            content = content.push(solar);
        }
        container(content.push(today).padding(14))
            .max_height(max_height)
            .clip(true)
            .width(328)
            .style(|_| container::background(palette::PANEL).border(border::rounded(14)))
            .into()
    }
}

fn solar_time(label: &'static str, time: Option<chrono::NaiveTime>) -> Element<'static, Message> {
    let value = time.map_or_else(|| "—".into(), |time| time.format("%H:%M").to_string());
    column![
        text(label).size(13).color(palette::MUTED),
        text(value).size(16)
    ]
    .align_x(Center)
    .width(Fill)
    .spacing(3)
    .into()
}

#[cfg(test)]
mod tests {
    use super::{Message, NaiveDate, State, WEEKDAYS};

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    #[test]
    fn moon_finishes_after_the_panel_without_animating_the_bar() {
        use std::time::{Duration, Instant};

        let now = chrono::Local::now();
        let sky = crate::sky::Today::new(now, None);
        let bar = sky.moon();
        let mut state = State::new(now.date_naive());
        let start = Instant::now();
        state.open(start, &sky);
        let initial = state.reveal.as_ref().unwrap().moon.clone();
        state.tick(start + Duration::from_millis(200), &sky);
        let midway = state.reveal.as_ref().unwrap();
        assert_eq!(midway.height, 600.);
        assert_ne!(midway.moon, initial);
        assert_ne!(midway.moon, sky.calendar_moon(1.));
        state.tick(start + Duration::from_millis(400), &sky);
        assert!(!state.animating());
        assert_eq!(sky.moon(), bar);
        state.open(start + Duration::from_secs(1), &sky);
        assert_eq!(state.reveal.as_ref().unwrap().moon, initial);
    }

    #[test]
    fn weeks_start_on_monday_and_end_on_sunday() {
        assert_eq!(WEEKDAYS, ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]);
        let june = State::new(date(2026, 6, 1));
        assert_eq!(june.cell(0), Some(date(2026, 6, 1)));
        let march = State::new(date(2026, 3, 1));
        assert_eq!(march.cell(5), None);
        assert_eq!(march.cell(6), Some(date(2026, 3, 1)));
        assert_eq!(march.cell(36), Some(date(2026, 3, 31)));
        assert_eq!(march.cell(37), None);
    }

    #[test]
    fn browsing_from_the_31st_handles_leap_days_and_year_changes() {
        let mut state = State::new(date(2023, 12, 31));
        state.update(Message::Next);
        assert_eq!(state.month, date(2024, 1, 1));
        state.update(Message::Next);
        assert_eq!(state.cell(31), Some(date(2024, 2, 29)));
        assert_eq!(state.cell(32), None);
        state.update(Message::Today);
        assert_eq!(state.month, date(2023, 12, 1));
    }

    #[test]
    fn midnight_follows_today_without_interrupting_browsing() {
        let mut state = State::new(date(2026, 12, 31));
        state.refresh(date(2027, 1, 1));
        assert_eq!(state.month, date(2027, 1, 1));
        state.update(Message::Previous);
        state.refresh(date(2027, 2, 1));
        assert_eq!(state.month, date(2026, 12, 1));
        state.update(Message::Today);
        assert_eq!(state.month, date(2027, 2, 1));
    }
}
