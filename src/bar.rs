use std::time::Duration;

use chrono::Local;
use iced::futures::{SinkExt, Stream};
use iced::widget::{container, row, sensor, space, text};
use iced::{Center, Element, Fill, Task, border, color, window};
use iced_exwlshell::actions::RegionActionCB;
use iced_wayland_subscriber::ExWlOutputInfo;

use crate::Message;

pub const HEIGHT: u32 = 40;
const INSET: i32 = 4;
const FORMAT: &str = "%a, %b %d  %H:%M";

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

#[derive(Default)]
pub struct State {
    pub output: Option<Output>,
    width: Option<f32>,
    center: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub enum Measurement {
    Bar(f32),
    Center(f32),
}

impl State {
    pub fn on(&self, id: u32) -> bool {
        self.output.as_ref().is_some_and(|o| o.id == id)
    }

    pub fn measure(&mut self, id: window::Id, measurement: Measurement) -> Task<Message> {
        let (slot, width) = match measurement {
            Measurement::Bar(w) => (&mut self.width, w),
            Measurement::Center(w) => (&mut self.center, w),
        };
        if slot.replace(width) == Some(width) {
            return Task::none();
        }
        let (Some(width), Some(center)) = (self.width, self.center) else {
            return Task::none();
        };
        let (x, w) = centered(width, center);
        Task::done(Message::SetInputRegion {
            id,
            callback: RegionActionCB::new(move |region| {
                if let Err(e) = region.add(x, INSET, w, HEIGHT as i32 - 2 * INSET) {
                    eprintln!("Bar input region: {e:?}");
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

pub fn now() -> String {
    Local::now().format(FORMAT).to_string()
}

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

pub fn view(id: window::Id, clock: &str, ready: bool) -> Element<'_, Message> {
    // Wait for the shell event before mounting sensors so their initial measurements are retained.
    if !ready {
        return space().width(Fill).into();
    }
    let pill = container(text(clock).size(15))
        .height(HEIGHT as f32 - 2. * INSET as f32)
        .align_y(Center)
        .padding([0, 12])
        .style(|_| container::background(color!(0x1e1e2e, 0.9)).border(border::rounded(10)));
    let center = sensor(pill)
        .on_show(move |s| Message::Measured(id, Measurement::Center(s.width)))
        .on_resize(move |s| Message::Measured(id, Measurement::Center(s.width)));
    sensor(
        row![space().width(Fill), center, space().width(Fill)]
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
    fn clock_includes_leading_zeros_and_rolls_over() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).expect("valid date");
        let time = date.and_hms_opt(9, 7, 59).expect("valid time");
        assert_eq!(time.format(FORMAT).to_string(), "Sun, Dec 20  09:07");
        assert_eq!(
            (time + chrono::TimeDelta::seconds(1))
                .format(FORMAT)
                .to_string(),
            "Sun, Dec 20  09:08"
        );
    }
}
