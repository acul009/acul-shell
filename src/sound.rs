//! Shell-wide audio state. The popup and bar share optimistic volume changes.
mod backend;

use crate::palette;
use iced::futures::Stream;
use iced::mouse::ScrollDelta;
use iced::widget::{button, column, container, row, scrollable, slider, svg, text};
use iced::{Center, Element, Fill, border};
use tokio::sync::mpsc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Direction {
    Output,
    Input,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Id {
    index: u32,
    name: String,
}

#[derive(Clone, Debug)]
struct Device {
    id: Id,
    label: String,
    volume: u32,
    muted: bool,
}

#[derive(Clone, Debug, Default)]
struct Devices {
    outputs: Vec<Device>,
    output: Option<Id>,
    inputs: Vec<Device>,
    input: Option<Id>,
    epochs: [u64; 2],
}

impl Devices {
    fn choices(&self, direction: Direction) -> &[Device] {
        match direction {
            Direction::Output => &self.outputs,
            Direction::Input => &self.inputs,
        }
    }

    fn current(&self, direction: Direction) -> Option<&Device> {
        let id = match direction {
            Direction::Output => self.output.as_ref()?,
            Direction::Input => self.input.as_ref()?,
        };
        self.choices(direction).iter().find(|d| &d.id == id)
    }

    fn target(&self, direction: Direction) -> Option<Target> {
        Some(Target {
            id: self.current(direction)?.id.clone(),
            direction,
            epoch: self.epochs[direction as usize],
        })
    }

    fn accepts(&self, change: &Change) -> bool {
        match change {
            Change::Volume(t, _) | Change::Mute(t, _) => {
                self.target(t.direction).as_ref() == Some(t)
            }
            Change::Select(t) => {
                t.epoch == self.epochs[t.direction as usize]
                    && self.choices(t.direction).iter().any(|d| d.id == t.id)
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Target {
    direction: Direction,
    id: Id,
    epoch: u64,
}

#[derive(Clone, Debug)]
enum Change {
    Volume(Target, u8),
    Mute(Target, bool),
    Select(Target),
}

impl Change {
    fn supersedes(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Volume(a, _), Self::Volume(b, _))
            | (Self::Mute(a, _), Self::Mute(b, _))
            | (Self::Select(a), Self::Select(b)) => a.direction == b.direction,
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct State {
    wheel: f32,
    devices: Devices,
    sender: Option<mpsc::Sender<Change>>,
    writing: Option<Change>,
    queued: Vec<Change>,
}

#[derive(Clone, Debug)]
pub struct Message(Event);

#[derive(Clone, Debug)]
enum Event {
    Ready(mpsc::Sender<Change>),
    Snapshot(Box<Devices>, bool),
    Offline,
    Change(Change),
    Wheel(ScrollDelta),
    ToggleMute,
}

pub fn listen() -> impl Stream<Item = Message> {
    backend::listen()
}

impl Message {
    pub fn wheel(delta: ScrollDelta) -> Self {
        Self(Event::Wheel(delta))
    }
    pub const TOGGLE_MUTE: Self = Self(Event::ToggleMute);
}

impl State {
    fn displayed(&self, direction: Direction) -> Option<Device> {
        let mut device = self.devices.current(direction)?.clone();
        for change in self
            .writing
            .iter()
            .chain(&self.queued)
            .filter(|c| self.devices.accepts(c))
        {
            match change {
                Change::Volume(t, volume) if t.direction == direction => {
                    device.volume = u32::from(*volume)
                }
                Change::Mute(t, value) if t.direction == direction => device.muted = *value,
                _ => {}
            }
        }
        Some(device)
    }

    pub fn update(&mut self, message: Message) {
        let change = match message.0 {
            Event::Ready(sender) => {
                self.sender = Some(sender);
                return;
            }
            Event::Snapshot(devices, completed) => {
                if self.devices.epochs[0] != devices.epochs[0] {
                    self.wheel = 0.;
                }
                self.devices = *devices;
                if completed {
                    self.writing = None;
                }
                self.queued.retain(|c| self.devices.accepts(c));
                self.send_next();
                return;
            }
            Event::Offline => {
                *self = Self::default();
                return;
            }
            Event::Change(change) => change,
            Event::Wheel(delta) => {
                let y = match delta {
                    ScrollDelta::Pixels { y, .. } => y / 60.,
                    ScrollDelta::Lines { y, .. } => y,
                };
                let Some(t) = self.devices.target(Direction::Output) else {
                    return;
                };
                let Some(device) = self.displayed(Direction::Output) else {
                    return;
                };
                // Accumulate touchpad movement, with at most one step per event.
                self.wheel += y;
                if self.wheel.abs() < 1. {
                    return;
                }
                let up = self.wheel > 0.;
                self.wheel = self.wheel.fract();
                let value = if up {
                    device.volume.saturating_add(5)
                } else {
                    device.volume.saturating_sub(5)
                };
                Change::Volume(t, value.min(100) as u8)
            }
            Event::ToggleMute => {
                let Some(t) = self.devices.target(Direction::Output) else {
                    return;
                };
                let Some(device) = self.displayed(Direction::Output) else {
                    return;
                };
                Change::Mute(t, !device.muted)
            }
        };
        if self.devices.accepts(&change) {
            self.queued.retain(|old| !change.supersedes(old));
            self.queued.push(change);
            self.send_next();
        }
    }

    // One in flight, plus at most one latest value per control.
    fn send_next(&mut self) {
        if self.writing.is_none()
            && !self.queued.is_empty()
            && let Some(sender) = &self.sender
        {
            let change = self.queued.remove(0);
            if sender.try_send(change.clone()).is_ok() {
                self.writing = Some(change);
            }
        }
    }

    pub fn icon(&self) -> svg::Handle {
        let icon: &'static [u8] = match self.displayed(Direction::Output) {
            None => include_bytes!("sound/offline.svg"),
            Some(device) if device.muted => include_bytes!("sound/muted.svg"),
            Some(device) if device.volume == 0 => include_bytes!("sound/silent.svg"),
            Some(device) if device.volume < 50 => include_bytes!("sound/low.svg"),
            Some(_) => include_bytes!("sound/high.svg"),
        };
        svg::Handle::from_memory(icon)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let mut body = column![text("Sound").size(21)].spacing(14).align_x(Center);
        if self.sender.is_none() {
            body = body.push(text("Audio unavailable").color(palette::MUTED));
        } else {
            for (direction, label) in [
                (Direction::Output, "Output"),
                (Direction::Input, "Microphone"),
            ] {
                let choices = self.devices.choices(direction);
                let current = self.devices.current(direction);
                if let (Some(device), Some(target)) =
                    (self.displayed(direction), self.devices.target(direction))
                {
                    let mute = button(text(if device.muted { "Unmute" } else { "Mute" }).size(14))
                        .style(button::subtle)
                        .on_press(Message(Event::Change(Change::Mute(
                            target.clone(),
                            !device.muted,
                        ))));
                    body = body.push(
                        column![
                            row![
                                text(label).width(Fill),
                                text(format!("{}%", device.volume)).size(14),
                                mute
                            ]
                            .align_y(Center)
                            .spacing(10),
                            text(device.label).size(14).color(palette::MUTED),
                            slider(0..=100, device.volume.min(100) as u8, move |v| Message(
                                Event::Change(Change::Volume(target.clone(), v))
                            )),
                        ]
                        .spacing(6),
                    );
                } else if choices.is_empty() {
                    body = body.push(
                        text(format!("{label} unavailable"))
                            .size(14)
                            .color(palette::MUTED),
                    );
                } else {
                    body = body.push(text(label));
                }
                if choices.len() > 1 || current.is_none() && !choices.is_empty() {
                    let options = column(choices.iter().map(|device| {
                        let selected = current.is_some_and(|d| d.id == device.id);
                        button(text(&device.label).size(14))
                            .width(Fill)
                            .padding(8)
                            .style(if selected {
                                button::primary
                            } else {
                                button::subtle
                            })
                            .on_press(Message(Event::Change(Change::Select(Target {
                                direction,
                                id: device.id.clone(),
                                epoch: self.devices.epochs[direction as usize],
                            }))))
                            .into()
                    }))
                    .spacing(4);
                    body = body.push(container(scrollable(options)).max_height(150));
                }
            }
        }
        container(body.width(Fill))
            .width(328)
            .padding(14)
            .clip(true)
            .style(|_| {
                container::background(palette::PANEL.scale_alpha(0.92)).border(border::rounded(14))
            })
            .into()
    }
}
