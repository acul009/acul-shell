#![forbid(unsafe_code)]

mod bar;

use std::collections::HashMap;

use iced::{Color, Element, Subscription, Task, Theme, theme, window};
use iced_exwlshell::reexport::{Anchor, KeyboardInteractivity, Layer, LayerSize};
use iced_exwlshell::settings::{ExWlSettings, LayerShellSettings, StartMode};
use iced_exwlshell::to_exwlshell_message;
use iced_wayland_subscriber::shell::{self, ShellEvent};

fn main() -> iced_exwlshell::Result {
    let (shell_broadcast, events) = shell::channel();
    iced_exwlshell::daemon(
        move || Shell {
            events: events.clone(),
            bars: HashMap::new(),
            clock: bar::now(),
        },
        || String::from("acul-shell"),
        Shell::update,
        Shell::view,
    )
    .theme(Theme::Dark)
    .style(|_, _| theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: iced::color!(0xcdd6f4),
    })
    .subscription(Shell::subscription)
    .wl_settings(ExWlSettings {
        layer_settings: LayerShellSettings {
            start_mode: StartMode::AllScreens,
            size: LayerSize::fill_width(bar::HEIGHT),
            exclusive_zone: bar::HEIGHT as i32,
            anchor: Anchor::Top | Anchor::Left | Anchor::Right,
            layer: Layer::Top,
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        },
        shell_broadcast,
        ..Default::default()
    })
    .run()
}

struct Shell {
    events: shell::ShellReceiver,
    bars: HashMap<window::Id, bar::State>,
    clock: String,
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
enum Message {
    Clock(String),
    Opened(window::Id),
    Closed(window::Id),
    Associated(window::Id, Option<bar::Output>),
    Updated(bar::Output),
    Removed(u32),
    Measured(window::Id, bar::Measurement),
}

impl Shell {
    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(bar::clock).map(Message::Clock),
            self.events.listen().filter_map(|event| match event {
                ShellEvent::NewShell(info) => Some(Message::Opened(info.window)),
                ShellEvent::Closed(id) => Some(Message::Closed(id)),
                ShellEvent::WindowOutputChanged { window, output } => Some(Message::Associated(
                    window,
                    output.as_ref().map(bar::Output::from),
                )),
                ShellEvent::OutputAdded(output) | ShellEvent::OutputUpdated(output) => {
                    Some(Message::Updated(bar::Output::from(&output)))
                }
                ShellEvent::OutputRemoved(output) => Some(Message::Removed(output.id)),
                _ => None,
            }),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Clock(clock) => self.clock = clock,
            Message::Opened(id) => {
                self.bars.entry(id).or_default();
            }
            Message::Closed(id) => {
                self.bars.remove(&id);
            }
            Message::Associated(id, output) => {
                if let Some(state) = self.bars.get_mut(&id) {
                    state.output = output;
                }
            }
            Message::Updated(output) => {
                for state in self.bars.values_mut().filter(|state| state.on(output.id)) {
                    state.output = Some(output.clone());
                }
            }
            Message::Removed(id) => {
                for state in self.bars.values_mut().filter(|state| state.on(id)) {
                    state.output = None;
                }
            }
            Message::Measured(id, measurement) => {
                if let Some(state) = self.bars.get_mut(&id) {
                    return state.measure(id, measurement);
                }
            }
            // The Wayland runtime intercepts the macro-generated action variants.
            _ => {}
        }
        Task::none()
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        bar::view(id, &self.clock, self.bars.contains_key(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_and_output_changes_leave_other_bars_intact() {
        let mut shell = Shell {
            events: shell::channel().1,
            bars: HashMap::new(),
            clock: String::new(),
        };
        let a = window::Id::unique();
        let b = window::Id::unique();
        let first = bar::Output { id: 1, name: None };
        let second = bar::Output {
            id: 2,
            name: Some("DP-2".into()),
        };
        for event in [
            Message::Opened(a),
            Message::Opened(b),
            Message::Associated(a, Some(first.clone())),
            Message::Associated(b, Some(first)),
            Message::Opened(b),
            Message::Associated(a, Some(second)),
            Message::Updated(bar::Output {
                id: 1,
                name: Some("DP-1".into()),
            }),
        ] {
            let _ = shell.update(event);
        }
        assert_eq!(
            shell.bars[&b]
                .output
                .as_ref()
                .and_then(|o| o.name.as_deref()),
            Some("DP-1")
        );
        let _ = shell.update(Message::Removed(1));
        assert!(shell.bars[&a].on(2));
        assert!(shell.bars[&b].output.is_none());
        for id in [b, b, a] {
            let _ = shell.update(Message::Closed(id));
        }
        assert!(shell.bars.is_empty());
    }
}
