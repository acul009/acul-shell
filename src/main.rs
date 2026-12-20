#![forbid(unsafe_code)]

mod bar;
mod ipc;
mod workspaces;

use std::collections::HashMap;

use clap::Parser;
use iced::{Color, Element, Subscription, Task, Theme, theme, window};
use iced_exwlshell::reexport::{Anchor, KeyboardInteractivity, Layer, LayerSize};
use iced_exwlshell::settings::{ExWlSettings, LayerShellSettings, StartMode};
use iced_exwlshell::to_exwlshell_message;
use iced_wayland_subscriber::shell::{self, ShellEvent};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("Could not send command to acul-shell. Is the shell running? {0}")]
    Command(std::io::Error),
    #[error("Could not bind the shell control socket: {0}")]
    Bind(std::io::Error),
    #[error(transparent)]
    Wayland(#[from] iced_exwlshell::Error),
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Error> {
    if let Some(command) = ipc::Cli::parse().command {
        return command.send().map_err(Error::Command);
    }
    let (_guard, listener) = ipc::bind().map_err(Error::Bind)?;
    let (shell_broadcast, events) = shell::channel();
    iced_exwlshell::daemon(
        move || Shell {
            events: events.clone(),
            bars: HashMap::new(),
            workspaces: Vec::new(),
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
    .subscription(move |shell| shell.subscription(listener.clone()))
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
    .run()?;
    Ok(())
}

struct Shell {
    events: shell::ShellReceiver,
    bars: HashMap<window::Id, bar::State>,
    clock: String,
    workspaces: Vec<niri_ipc::Workspace>,
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
enum Message {
    Quit,
    Workspaces(Vec<niri_ipc::Workspace>),
    Focus(u64),
    FocusRequested,
    Clock(String),
    Opened(window::Id),
    Closed(window::Id),
    Associated(window::Id, Option<bar::Output>),
    Updated(bar::Output),
    Removed(u32),
    Measured(window::Id, bar::Measurement),
}

impl Shell {
    fn subscription(&self, listener: ipc::Listener) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run_with(listener, ipc::listen),
            Subscription::run(workspaces::listen),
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
            Message::Quit => return iced::exit(),
            Message::Workspaces(workspaces) => self.workspaces = workspaces,
            Message::Focus(id) => {
                return Task::perform(workspaces::focus(id), |_| Message::FocusRequested);
            }
            Message::FocusRequested => {}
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
        let Some(bar) = self.bars.get(&id) else {
            return iced::widget::space().width(iced::Fill).into();
        };
        let output = bar
            .output
            .as_ref()
            .and_then(|output| output.name.as_deref());
        bar::view(
            id,
            &self.clock,
            workspaces::for_output(&self.workspaces, output),
        )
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
            workspaces: Vec::new(),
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
