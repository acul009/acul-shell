//! Per-output status bar and Wayland input regions.
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDateTime};
use iced::futures::{SinkExt, Stream};
use iced::widget::{button, container, row, scrollable, sensor, space, svg, text};
use iced::{Center, Element, Fill, Task, border, color, window};
use iced_exwlshell::actions::RegionActionCB;
use iced_wayland_subscriber::ExWlOutputInfo;

use crate::{Message, tray};

/// Logical height reserved on each display.
pub const HEIGHT: u32 = 40;
const INSET: i32 = 4;
const SESSION_WIDTH: i32 = 44;
const GAP: i32 = 4;
const TRAY_END: i32 = INSET + SESSION_WIDTH + GAP;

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
    /// Horizontal tray anchor in bar coordinates, accounting for scrolling.
    pub fn icon_x(&self, index: usize) -> Option<i32> {
        let start = self.width? - TRAY_END as f32 - self.right? + 12.;
        let x = start + 30. * index as f32 - self.offset + 4.;
        Some(x.round().clamp(0., (self.width? - 20.).max(0.)) as i32)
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
                if let Err(e) = region.add(x, INSET, w, HEIGHT as i32 - 2 * INSET) {
                    eprintln!("Bar input region: {e:?}");
                }
                if left > 0
                    && let Err(e) = region.add(INSET, INSET, left, HEIGHT as i32 - 2 * INSET)
                {
                    eprintln!("Workspace input region: {e:?}");
                }
                if right > 0
                    && let Err(e) = region.add(
                        width as i32 - TRAY_END - right,
                        INSET,
                        right,
                        HEIGHT as i32 - 2 * INSET,
                    )
                {
                    eprintln!("Tray input region: {e:?}");
                }
                if let Err(e) = region.add(
                    width as i32 - INSET - SESSION_WIDTH,
                    INSET,
                    SESSION_WIDTH,
                    HEIGHT as i32 - 2 * INSET,
                ) {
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

/// Initial local clock label before the first subscription event.
pub fn now() -> String {
    format_clock(Local::now().naive_local())
}

fn format_clock(time: NaiveDateTime) -> String {
    let weekdays = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
    let day = weekdays[time.weekday().num_days_from_monday() as usize];
    format!("{day} {}", time.format("%d.%m.%Y | %H:%M"))
}

/// Emit only changes to the displayed time.
pub fn clock() -> impl Stream<Item = String> {
    iced::stream::channel(
        1,
        |mut output: iced::futures::channel::mpsc::Sender<String>| async move {
            let mut last = String::new();
            loop {
                let time = now();
                if time != last {
                    if output.send(time.clone()).await.is_err() {
                        break;
                    }
                    last = time;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        },
    )
}

fn pill<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .height(HEIGHT as f32 - 2. * INSET as f32)
        .align_y(Center)
        .padding([0, 12])
        .style(|_| container::background(color!(0x1e1e2e, 0.9)).border(border::rounded(10)))
        .into()
}

fn workspace_buttons(workspaces: &[niri_ipc::Workspace]) -> Element<'_, Message> {
    let buttons = row(workspaces.iter().map(|workspace| {
        let active = workspace.is_active;
        button(
            text(workspace.idx.to_string())
                .size(14)
                .center()
                .width(Fill),
        )
        .padding([4, 3])
        .width(if workspace.idx >= 100 { 36 } else { 28 })
        .style(move |theme, status| {
            let mut style = if active {
                button::Style {
                    background: Some(color!(0xb4befe).into()),
                    text_color: color!(0x1e1e2e),
                    ..Default::default()
                }
            } else {
                button::subtle(theme, status)
            };
            style.border = style.border.rounded(7);
            style
        })
        .on_press(Message::Focus(workspace.id))
        .into()
    }))
    .spacing(3);
    pill(scrollable(buttons).horizontal())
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

/// Lay out the workspace strip and tray around the centered clock.
pub fn view<'a>(
    id: window::Id,
    clock: &'a str,
    workspaces: &'a [niri_ipc::Workspace],
    items: &'a [tray::Item],
) -> Element<'a, Message> {
    let left = side(
        id,
        (!workspaces.is_empty()).then(|| workspace_buttons(workspaces)),
        Measurement::Left,
    );
    let center = sensor(pill(text(clock).size(15)))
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
    .width(20)
    .height(20);
    let session = button(container(icon).center(Fill))
        .padding(0)
        .width(SESSION_WIDTH as f32)
        .height((HEIGHT as i32 - 2 * INSET) as f32)
        .style(|_, status| button::Style {
            background: Some(
                match status {
                    button::Status::Hovered | button::Status::Pressed => color!(0x45475a),
                    _ => color!(0x1e1e2e, 0.9),
                }
                .into(),
            ),
            border: border::rounded(10),
            ..Default::default()
        })
        .on_press(Message::OpenSession(id));
    let right = row![container(tray).align_right(Fill).clip(true), session]
        .spacing(GAP as f32)
        .width(Fill);
    sensor(
        row![
            container(left).width(Fill).clip(true),
            center,
            container(right).width(Fill).clip(true)
        ]
        .spacing(GAP as f32)
        .padding(INSET as u16)
        .width(Fill),
    )
    .on_show(move |s| Message::Measured(id, Measurement::Bar(s.width)))
    .on_resize(move |s| Message::Measured(id, Measurement::Bar(s.width)))
    .into()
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
            right: Some(82.),
            offset: 0.,
            ..Default::default()
        };
        assert_eq!(state.icon_x(0), Some(1162));
        assert_eq!(state.icon_x(1), Some(1192));
        let scrolled = State {
            offset: 30.,
            ..state
        };
        assert_eq!(scrolled.icon_x(1), Some(1162));
    }

    #[test]
    fn clock_uses_german_weekdays_and_24_hour_time() {
        let monday = chrono::NaiveDate::from_ymd_opt(2026, 12, 21).expect("valid date");
        let time = monday.and_hms_opt(0, 19, 0).expect("valid time");
        assert_eq!(format_clock(time), "Mo 21.12.2026 | 00:19");
        for (offset, day) in ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
            .iter()
            .enumerate()
        {
            assert!(format_clock(time + chrono::TimeDelta::days(offset as i64)).starts_with(day));
        }
    }

    #[test]
    fn clock_rolls_over_at_midnight() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).expect("valid date");
        let time = date.and_hms_opt(23, 59, 59).expect("valid time");
        assert_eq!(format_clock(time), "Do 31.12.2026 | 23:59");
        assert_eq!(
            format_clock(time + chrono::TimeDelta::seconds(1)),
            "Fr 01.01.2027 | 00:00"
        );
    }
}
