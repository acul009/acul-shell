//! Read-only Ethernet status shared across all outputs.
mod backend;

use iced::futures::{SinkExt, Stream};
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Center, Element, Fill, Subscription, Task, border, clipboard, window};
use std::net::IpAddr;
use std::time::{Duration, Instant};

use crate::palette;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum Status {
    #[default]
    Unavailable,
    Missing,
    Wired(Link),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    path: String,
    interface: String,
    active: bool,
    carrier: bool,
    speed: u32,
    addresses: Vec<IpAddr>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Changed(Status),
    Copy(window::Id, u64, IpAddr),
    Sample(window::Id, u64, Option<Sample>),
}

#[derive(Default)]
pub struct State {
    status: Status,
    epoch: u64,
    rates: Option<(window::Id, Sample, Option<[f64; 2]>)>,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    time: Instant,
    bytes: [u64; 2],
}

impl Sample {
    fn rates(self, previous: Self) -> Option<[f64; 2]> {
        let elapsed = self.time.checked_duration_since(previous.time)?;
        if elapsed.is_zero() {
            return None;
        }
        let rate = |i: usize| {
            Some(self.bytes[i].checked_sub(previous.bytes[i])? as f64 / elapsed.as_secs_f64())
        };
        Some([rate(0)?, rate(1)?])
    }
}

fn samples((id, epoch, name): &(window::Id, u64, String)) -> impl Stream<Item = Message> + use<> {
    let (id, epoch, name) = (*id, *epoch, name.clone());
    iced::stream::channel(1, async move |mut sender| {
        loop {
            let device = name.clone();
            let sample = tokio::task::spawn_blocking(move || {
                backend::read_counters(std::path::Path::new("/sys/class/net"), &device)
            })
            .await
            .ok()
            .flatten();
            if sender
                .send(Message::Sample(id, epoch, sample))
                .await
                .is_err()
            {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
}

impl State {
    pub fn connected(&self) -> bool {
        matches!(&self.status, Status::Wired(link) if link.active)
    }

    pub fn subscription(&self, menu: Option<window::Id>) -> Subscription<Message> {
        let events = Subscription::run(backend::listen).map(Message::Changed);
        if let (Some(id), Status::Wired(link)) = (menu, &self.status)
            && link.active
        {
            Subscription::batch([
                events,
                Subscription::run_with((id, self.epoch, link.interface.clone()), samples),
            ])
        } else {
            events
        }
    }

    pub fn update(&mut self, message: Message, menu: Option<window::Id>) -> Task<Message> {
        match message {
            Message::Changed(status) => {
                let same_link = matches!(
                    (&self.status, &status),
                    (Status::Wired(old), Status::Wired(new))
                        if old.path == new.path && old.interface == new.interface
                            && old.active == new.active && old.carrier == new.carrier
                );
                if !same_link {
                    self.epoch = self.epoch.wrapping_add(1);
                    self.rates = None;
                }
                self.status = status;
            }
            Message::Sample(id, epoch, sample) => {
                if menu == Some(id) && self.epoch == epoch && self.connected() {
                    self.rates = sample.map(|current| {
                        let rates = self
                            .rates
                            .filter(|(source, _, _)| *source == id)
                            .and_then(|(_, previous, _)| current.rates(previous));
                        (id, current, rates)
                    });
                }
            }
            Message::Copy(id, epoch, address) => {
                if menu == Some(id)
                    && self.epoch == epoch
                    && let Status::Wired(link) = &self.status
                    && link.active
                    && link.addresses.contains(&address)
                {
                    return clipboard::write(address.to_string());
                }
            }
        }
        Task::none()
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        let label = match &self.status {
            Status::Unavailable => "NetworkManager unavailable",
            Status::Missing => "No Ethernet device",
            Status::Wired(link) if link.active => "Connected",
            Status::Wired(link) if link.carrier => "Cable connected · Inactive",
            Status::Wired(_) => "Disconnected",
        };
        let mut body = column![
            text("Ethernet").size(21),
            text(label).size(15).color(palette::MUTED)
        ]
        .align_x(Center)
        .spacing(10);
        if let Status::Wired(link) = &self.status {
            let mut device = row![text(link.interface.as_str()).width(Fill)];
            if link.carrier && link.speed > 0 {
                device = device.push(text(format!("{} Mbit/s", link.speed)).color(palette::MUTED));
            }
            body = body.push(device);
            if link.active {
                let rates = self
                    .rates
                    .filter(|(source, _, _)| *source == id)
                    .and_then(|(_, _, rates)| rates);
                body = body.push(row![
                    text(format!("↓ {}", rate_label(rates.map(|r| r[0])))).width(Fill),
                    text(format!("↑ {}", rate_label(rates.map(|r| r[1]))))
                ]);
                if link.addresses.is_empty() {
                    body = body.push(text("No IP address").size(14));
                } else {
                    let mut addresses = column![].spacing(4);
                    for &address in &link.addresses {
                        addresses = addresses.push(
                            button(
                                text(address.to_string())
                                    .size(14)
                                    .wrapping(text::Wrapping::Glyph),
                            )
                            .width(Fill)
                            .padding(8)
                            .style(button::subtle)
                            .on_press(Message::Copy(id, self.epoch, address)),
                        );
                    }
                    body = body
                        .push(
                            text("Click an address to copy")
                                .size(13)
                                .color(palette::MUTED),
                        )
                        .push(container(scrollable(addresses)).max_height(180));
                }
            }
        }
        container(body)
            .width(328)
            .padding(14)
            .clip(true)
            .style(|_| {
                container::background(palette::PANEL.scale_alpha(0.92)).border(border::rounded(14))
            })
            .into()
    }
}

fn rate_label(rate: Option<f64>) -> String {
    match rate {
        None => "—".into(),
        Some(v) if v >= 1048576. => format!("{:.1} MiB/s", v / 1048576.),
        Some(v) if v >= 1024. => format!("{:.1} KiB/s", v / 1024.),
        Some(v) => format!("{v:.0} B/s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn active() -> Link {
        Link {
            interface: "eth0".into(),
            path: "/device".into(),
            active: true,
            carrier: true,
            speed: 1000,
            addresses: vec!["192.0.2.1".parse().unwrap()],
        }
    }
    #[test]
    fn address_copy_checks_device_and_menu() {
        let mut state = State::default();
        let id = window::Id::unique();
        let mut link = active();
        let _ = state.update(Message::Changed(Status::Wired(link.clone())), Some(id));
        let copy = Message::Copy(id, state.epoch, link.addresses[0]);
        assert_eq!(state.update(copy.clone(), None).units(), 0);
        assert_eq!(
            state
                .update(copy.clone(), Some(window::Id::unique()))
                .units(),
            0
        );
        assert_eq!(state.update(copy.clone(), Some(id)).units(), 1);
        link.path = "/other".into();
        let _ = state.update(Message::Changed(Status::Wired(link)), Some(id));
        assert_eq!(state.update(copy, Some(id)).units(), 0);
    }
    #[test]
    fn menu_rates_survive_unrelated_updates_and_ignore_obsolete_samples() {
        let mut state = State::default();
        let id = window::Id::unique();
        let _ = state.update(Message::Changed(Status::Wired(active())), Some(id));
        let start = Instant::now();
        let epoch = state.epoch;
        let sample = |id, t, rx| {
            Message::Sample(
                id,
                epoch,
                Some(Sample {
                    time: start + Duration::from_secs(t),
                    bytes: [rx, 0],
                }),
            )
        };
        let _ = state.update(sample(id, 0, 20), Some(id));
        let _ = state.update(
            Message::Changed(Status::Wired(Link {
                speed: 100,
                ..active()
            })),
            Some(id),
        );
        let _ = state.update(sample(id, 2, 1044), Some(id));
        assert_eq!(state.rates.unwrap().2, Some([512., 0.]));
        let _ = state.update(sample(id, 3, 0), Some(id));
        assert_eq!(state.rates.unwrap().2, None);
        let _ = state.update(sample(id, 4, 50), None);
        let other = window::Id::unique();
        let _ = state.update(sample(other, 6, 1024), Some(other));
        assert_eq!(state.rates.unwrap().2, None);
        let _ = state.update(Message::Changed(Status::Missing), Some(other));
        let _ = state.update(sample(other, 7, 2048), Some(other));
        assert!(state.rates.is_none());
    }
    #[test]
    fn panel_handles_unavailable_disconnected_and_active_links() {
        let mut state = State::default();
        let id = window::Id::unique();
        for status in [
            Status::Unavailable,
            Status::Missing,
            Status::Wired(Link {
                active: false,
                ..active()
            }),
            Status::Wired(active()),
        ] {
            let _ = state.update(Message::Changed(status), Some(id));
            let _ = state.view(id);
            assert_eq!(state.subscription(None).units(), 1);
            assert_eq!(
                state.subscription(Some(id)).units(),
                if state.connected() { 2 } else { 1 }
            );
        }
    }
}
