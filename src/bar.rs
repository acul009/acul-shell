//! Per-output status bar and Wayland input regions.
mod constellation;

use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, NaiveDateTime};
use iced::futures::{SinkExt, Stream};
use iced::widget::{button, container, row, scrollable, sensor, space, svg, text};
use iced::{Center, Element, Fill, Task, border, window};
use iced_exwlshell::actions::RegionActionCB;
use iced_wayland_subscriber::ExWlOutputInfo;
use niri_ipc::Workspace;

use crate::{Menu, Message, controls, palette, tray};

const INSET: i32 = 4;
const BOX_SIZE: i32 = 32;
/// Reserve through the bottom edge of the boxes. Niri owns the gap below.
pub const HEIGHT: u32 = (INSET + BOX_SIZE) as u32;
const PADDING: i32 = 4;
/// Space inside each bar box after equal padding on all four sides.
pub const CONTENT_SIZE: i32 = BOX_SIZE - 2 * PADDING;
pub const ICON_SIZE: i32 = 20;
const GAP: i32 = 4;
const CONTROLS_END: i32 = INSET + BOX_SIZE + GAP;
const TRAY_END: i32 = CONTROLS_END + controls::WIDTH + GAP;

/// Wayland output identity and optional compositor name.
#[derive(Clone, Debug)]
pub struct Output {
    pub id: u32,
    pub name: Option<String>,
}

impl From<&ExWlOutputInfo> for Output {
    fn from(output: &ExWlOutputInfo) -> Self {
        Self {
            id: output.id,
            name: output.name.clone(),
        }
    }
}

/// Layout measurements for one bar surface.
#[derive(Default)]
pub struct State {
    pub output: Option<Output>,
    width: Option<f32>,
    center: Option<f32>,
    left: Option<f32>,
    right: Option<f32>,
    offset: f32,
    motion: Option<constellation::Motion>,
}

/// Layout and scroll changes that affect hit testing or popup placement.
#[derive(Debug, Clone, Copy)]
pub enum Measurement {
    Bar(f32),
    Center(f32),
    Left(f32),
    Right(f32),
    Offset(f32),
}

impl State {
    /// Only changes of active workspace in an unchanged local strip travel.
    pub fn transition(&mut self, before: &[Workspace], after: &[Workspace], now: Instant) {
        if !before.iter().map(|w| w.id).eq(after.iter().map(|w| w.id)) {
            self.reset_motion();
            return;
        }
        let (Some(from), Some(to)) = (
            before.iter().position(|w| w.is_active),
            after.iter().position(|w| w.is_active),
        ) else {
            self.reset_motion();
            return;
        };
        if from != to {
            self.motion = constellation::Motion::start(self.motion.take(), from, to, now);
        }
    }

    /// Whether this bar needs another frame.
    pub fn animating(&self) -> bool {
        self.motion.is_some()
    }

    /// Drop the animation as soon as the static halo can take over.
    pub fn tick(&mut self, now: Instant) {
        if let Some(motion) = &mut self.motion
            && motion.finished(now)
        {
            self.reset_motion();
        }
    }

    /// Discard positions relative to a previous output or workspace layout.
    pub fn reset_motion(&mut self) {
        self.motion = None;
    }

    /// Horizontal tray anchor in bar coordinates, accounting for scrolling.
    pub fn icon_x(&self, index: usize) -> Option<i32> {
        let start = self.width? - TRAY_END as f32 - self.right? + PADDING as f32;
        let x = start + tray::icon_offset(index) - self.offset;
        Some(
            x.round()
                .clamp(0., (self.width? - ICON_SIZE as f32).max(0.)) as i32,
        )
    }

    /// Whether this bar currently belongs to the given output.
    pub fn on(&self, id: u32) -> bool {
        self.output.as_ref().is_some_and(|o| o.id == id)
    }

    /// Rebuild the input region only when a measured width changes.
    pub fn measure(&mut self, id: window::Id, measurement: Measurement) -> Task<Message> {
        let (slot, width) = match measurement {
            Measurement::Bar(w) => (&mut self.width, w),
            Measurement::Center(w) => (&mut self.center, w),
            Measurement::Left(w) => (&mut self.left, w),
            Measurement::Right(w) => {
                if w == 0. {
                    self.offset = 0.;
                }
                (&mut self.right, w)
            }
            Measurement::Offset(x) => {
                self.offset = x;
                return Task::none();
            }
        };
        if slot.replace(width) == Some(width) {
            return Task::none();
        }
        let (Some(width), Some(center)) = (self.width, self.center) else {
            return Task::none();
        };
        let (x, w) = centered(width, center);
        let left = self.left.unwrap_or_default().ceil() as i32;
        let right = self.right.unwrap_or_default().ceil() as i32;
        Task::done(Message::SetInputRegion {
            id,
            callback: RegionActionCB::new(move |region| {
                if let Err(e) = region.add(x, INSET, w, BOX_SIZE) {
                    eprintln!("Bar input region: {e:?}");
                }
                if left > 0
                    && let Err(e) = region.add(INSET, INSET, left, BOX_SIZE)
                {
                    eprintln!("Workspace input region: {e:?}");
                }
                if right > 0
                    && let Err(e) =
                        region.add(width as i32 - TRAY_END - right, INSET, right, BOX_SIZE)
                {
                    eprintln!("Tray input region: {e:?}");
                }
                if let Err(e) = region.add(
                    width as i32 - CONTROLS_END - controls::WIDTH,
                    INSET,
                    controls::WIDTH,
                    BOX_SIZE,
                ) {
                    eprintln!("Controls input region: {e:?}");
                }
                if let Err(e) =
                    region.add(width as i32 - INSET - BOX_SIZE, INSET, BOX_SIZE, BOX_SIZE)
                {
                    eprintln!("Session input region: {e:?}");
                }
            }),
        })
    }
}

fn centered(width: f32, center: f32) -> (i32, i32) {
    let left = ((width - center) / 2.).floor() as i32;
    let right = ((width + center) / 2.).ceil() as i32;
    (left, right - left)
}

/// Both sides of the moon come from the same clock sample.
#[derive(Debug, PartialEq)]
pub struct Clock {
    date: String,
    time: String,
}

pub fn format_clock(time: NaiveDateTime) -> Clock {
    let day = crate::calendar::WEEKDAYS[time.weekday().num_days_from_monday() as usize];
    Clock {
        date: format!("{day} {}", time.format("%d.%m.%Y")),
        time: time.format("%H:%M").to_string(),
    }
}

/// Track absolute minutes and timezone changes, including repeated local hours.
pub fn clock() -> impl Stream<Item = DateTime<Local>> {
    iced::stream::channel(1, async move |mut output| {
        let mut last = None;
        loop {
            let time = Local::now();
            let minute = (time.timestamp().div_euclid(60), *time.offset());
            if last != Some(minute) {
                if output.send(time).await.is_err() {
                    break;
                }
                last = Some(minute);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
}

fn pill<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .height(BOX_SIZE as f32)
        .align_y(Center)
        .padding(PADDING as u16)
        .style(|_| {
            container::background(palette::PANEL.scale_alpha(0.9)).border(border::rounded(10))
        })
        .into()
}

fn menu_button<'a>(
    id: window::Id,
    menu: Menu,
    content: impl Into<Element<'a, Message>>,
) -> iced::widget::Button<'a, Message> {
    button(content)
        .padding(PADDING as u16)
        .height(BOX_SIZE as f32)
        .style(|_, status| button::Style {
            text_color: palette::TEXT,
            background: Some(
                match status {
                    button::Status::Hovered | button::Status::Pressed => palette::HOVER,
                    _ => palette::PANEL.scale_alpha(0.9),
                }
                .into(),
            ),
            border: border::rounded(10),
            ..Default::default()
        })
        .on_press(Message::OpenMenu(id, menu))
}

fn side<'a>(
    id: window::Id,
    content: Option<Element<'a, Message>>,
    measurement: fn(f32) -> Measurement,
) -> Element<'a, Message> {
    // Keep an empty side measurable so its old input region is cleared.
    let empty = content.is_none();
    let measure = move |size: iced::Size| {
        Message::Measured(id, measurement(if empty { 0. } else { size.width }))
    };
    sensor(content.unwrap_or_else(|| space().width(1).height(1).into()))
        .key(empty)
        .on_show(measure)
        .on_resize(measure)
        .into()
}

impl State {
    /// Lay out the workspace strip and tray around the centered clock.
    pub fn view<'a>(
        &self,
        id: window::Id,
        clock: &'a Clock,
        workspaces: &'a [Workspace],
        items: &'a [tray::Item],
        moon: svg::Handle,
        controls: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let left = side(
            id,
            (!workspaces.is_empty()).then(|| {
                let halo = self.motion.as_ref().map(constellation::Motion::position);
                pill(scrollable(constellation::view(workspaces, halo)).horizontal())
            }),
            Measurement::Left,
        );
        const LABEL_WIDTH: f32 = 110.;
        // Move both labels 2 px toward the moon without changing the box width.
        const OUTER_PADDING: f32 = 13.;
        const MOON_GAP: f32 = 9.;
        let center = sensor(
            menu_button(
                id,
                Menu::Calendar,
                row![
                    text(&clock.date)
                        .wrapping(text::Wrapping::None)
                        .size(14)
                        .color(palette::MUTED)
                        .width(LABEL_WIDTH)
                        .align_x(Center),
                    svg(moon).width(ICON_SIZE as f32).height(ICON_SIZE as f32),
                    text(&clock.time)
                        .size(18)
                        .font(iced::Font {
                            weight: iced::font::Weight::Medium,
                            ..iced::Font::default()
                        })
                        .width(LABEL_WIDTH)
                        .align_x(Center)
                ]
                .spacing(MOON_GAP)
                .align_y(Center),
            )
            .padding([PADDING as f32, OUTER_PADDING]),
        )
        .on_show(move |s| Message::Measured(id, Measurement::Center(s.width)))
        .on_resize(move |s| Message::Measured(id, Measurement::Center(s.width)));
        let icons = (!items.is_empty()).then(|| {
            pill(
                scrollable(tray::view(id, items))
                    .horizontal()
                    .on_scroll(move |viewport| {
                        Message::Measured(id, Measurement::Offset(viewport.absolute_offset().x))
                    }),
            )
        });
        let tray = side(id, icons, Measurement::Right);
        let icon = svg(svg::Handle::from_memory(
            include_bytes!("session.svg").as_slice(),
        ))
        .width(ICON_SIZE as f32)
        .height(ICON_SIZE as f32);
        let session =
            menu_button(id, Menu::Session, container(icon).center(Fill)).width(BOX_SIZE as f32);
        let right = row![
            container(tray).align_right(Fill).clip(true),
            pill(controls),
            session
        ]
        .spacing(GAP as f32)
        .width(Fill);
        sensor(
            row![
                container(left).width(Fill).clip(true),
                center,
                container(right).width(Fill).clip(true)
            ]
            .spacing(GAP as f32)
            .padding(iced::Padding::new(INSET as f32).bottom(0))
            .width(Fill),
        )
        .on_show(move |s| Message::Measured(id, Measurement::Bar(s.width)))
        .on_resize(move |s| Message::Measured(id, Measurement::Bar(s.width)))
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_bounds_round_outward_around_the_center() {
        assert_eq!(centered(1920., 200.), (860, 200));
        assert_eq!(centered(1025., 180.5), (422, 181));
    }

    #[test]
    fn workspace_region_tracks_size_changes_without_moving_clock() {
        let id = window::Id::unique();
        let mut state = State::default();
        let _ = state.measure(id, Measurement::Bar(1920.));
        let _ = state.measure(id, Measurement::Center(200.));
        for width in [86., 155., 155., 0.] {
            let _ = state.measure(id, Measurement::Left(width));
            assert_eq!(state.left, Some(width));
            assert_eq!(state.center, Some(200.));
        }
    }

    #[test]
    fn tray_anchor_uses_local_coordinates_and_scroll_offset() {
        let state = State {
            width: Some(1280.),
            right: Some(62.),
            offset: 0.,
            ..Default::default()
        };
        assert_eq!(state.icon_x(0), Some(1092));
        assert_eq!(state.icon_x(1), Some(1122));
        let scrolled = State {
            offset: 30.,
            ..state
        };
        assert_eq!(scrolled.icon_x(1), Some(1092));
    }

    #[test]
    fn narrow_bar_resets_scroll_when_tray_empties() {
        let id = window::Id::unique();
        let mut state = State::default();
        for measurement in [
            Measurement::Bar(640.),
            Measurement::Center(200.),
            Measurement::Right(62.),
            Measurement::Offset(90.),
        ] {
            let _ = state.measure(id, measurement);
        }
        assert_eq!(state.icon_x(3), Some(452));
        let _ = state.measure(id, Measurement::Right(0.));
        let _ = state.measure(id, Measurement::Right(32.));
        assert_eq!(state.icon_x(0), Some(482));
        assert_eq!(state.center, Some(200.));
    }

    #[test]
    fn clock_uses_german_weekdays_and_24_hour_time() {
        let monday = chrono::NaiveDate::from_ymd_opt(2026, 12, 21).expect("valid date");
        let time = monday.and_hms_opt(0, 19, 0).expect("valid time");
        assert_eq!(
            format_clock(time),
            Clock {
                date: "Mo 21.12.2026".into(),
                time: "00:19".into()
            }
        );
        for (offset, day) in ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
            .iter()
            .enumerate()
        {
            assert!(
                format_clock(time + chrono::TimeDelta::days(offset as i64))
                    .date
                    .starts_with(day)
            );
        }
    }

    #[test]
    fn clock_rolls_over_at_midnight() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).expect("valid date");
        let time = date.and_hms_opt(23, 59, 59).expect("valid time");
        assert_eq!(
            format_clock(time),
            Clock {
                date: "Do 31.12.2026".into(),
                time: "23:59".into()
            }
        );
        assert_eq!(
            format_clock(time + chrono::TimeDelta::seconds(1)),
            Clock {
                date: "Fr 01.01.2027".into(),
                time: "00:00".into()
            }
        );
    }
}
