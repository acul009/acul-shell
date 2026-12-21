//! Session controls for the bar's power menu.
use crate::palette;
use std::io;
use std::process::Command;

use iced::keyboard::key::Named;
use iced::widget::{button, column, container, row, text};
use iced::{Element, Fill, Task, border};

/// System operations available from the session popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Lock,
    Logout,
    Restart,
    Shutdown,
}

const ACTIONS: [Action; 4] = [
    Action::Lock,
    Action::Logout,
    Action::Restart,
    Action::Shutdown,
];

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Logout => "Logout",
            Self::Restart => "Restart",
            Self::Shutdown => "Shutdown",
        }
    }

    fn run(self) -> io::Result<()> {
        let (program, argument) = match self {
            Self::Lock => ("loginctl", "lock-session"),
            Self::Restart => ("systemctl", "reboot"),
            Self::Shutdown => ("systemctl", "poweroff"),
            Self::Logout => {
                // The user has already confirmed logout in the popup.
                let request = niri_ipc::Request::Action(niri_ipc::Action::Quit {
                    skip_confirmation: true,
                });
                return match niri_ipc::socket::Socket::connect()?
                    .send(request)?
                    .map_err(io::Error::other)?
                {
                    niri_ipc::Response::Handled => Ok(()),
                    response => Err(io::Error::other(format!(
                        "Unexpected niri response: {response:?}"
                    ))),
                };
            }
        };
        let output = Command::new(program).arg(argument).output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "{program} {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }
}

/// Selection and pending confirmation belong to one popup instance.
#[derive(Default)]
pub struct State {
    selected: usize,
    confirm: Option<Action>,
    busy: bool,
    error: Option<String>,
}

/// User input and completion of an asynchronous system request.
#[derive(Clone, Debug)]
pub enum Message {
    Key(Named),
    Choose(Action),
    Confirm(Action),
    Cancel,
    Finished(Result<(), String>),
}

impl State {
    /// Only a matching confirmation may end the session or power off the machine.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let action = match message {
            Message::Finished(Err(error)) => {
                self.busy = false;
                self.error = Some(error);
                return Task::none();
            }
            _ if self.busy => return Task::none(),
            Message::Cancel => {
                self.confirm = None;
                return Task::none();
            }
            Message::Confirm(action) if self.confirm == Some(action) => action,
            _ if self.confirm.is_some() => return Task::none(),
            Message::Key(key @ (Named::ArrowDown | Named::ArrowUp)) => {
                let step = if key == Named::ArrowDown {
                    1
                } else {
                    ACTIONS.len() - 1
                };
                self.selected = (self.selected + step) % ACTIONS.len();
                return Task::none();
            }
            Message::Key(Named::Enter | Named::Space) => ACTIONS[self.selected],
            Message::Choose(action) => action,
            _ => return Task::none(),
        };
        self.error = None;
        if action != Action::Lock && self.confirm.is_none() {
            self.confirm = Some(action);
            return Task::none();
        }
        self.confirm = None;
        self.busy = true;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || action.run())
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| format!("{} failed: {error}", action.label()))
            },
            Message::Finished,
        )
    }

    /// Show the available actions, confirmation prompt or request status.
    pub fn view(&self) -> Element<'_, Message> {
        let mut body = column![].spacing(4);
        if self.busy {
            body = body.push(text("Please wait…").size(14));
        } else if let Some(action) = self.confirm {
            body = body
                .push(text(format!("{}?", action.label())).size(16))
                .push(text("Unsaved work may be lost.").size(14))
                .push(
                    row![
                        button("Cancel")
                            .style(button::subtle)
                            .on_press(Message::Cancel),
                        button(action.label())
                            .style(button::danger)
                            .on_press(Message::Confirm(action))
                    ]
                    .spacing(8),
                );
        } else {
            for (index, action) in ACTIONS.into_iter().enumerate() {
                let selected = index == self.selected;
                body = body.push(
                    button(text(action.label()).size(15))
                        .width(Fill)
                        .padding([8, 12])
                        .style(move |theme, status| {
                            let mut style = button::subtle(theme, status);
                            if selected {
                                style.background = Some(palette::HOVER.into());
                                style.text_color = theme.palette().primary;
                            }
                            style.border = border::rounded(7);
                            style
                        })
                        .on_press(Message::Choose(action)),
                );
            }
            if let Some(error) = &self.error {
                body = body.push(text(error).size(14).color(palette::ERROR));
            }
        }
        container(body)
            .width(240)
            .padding(10)
            .style(|_| container::background(palette::PANEL).border(border::rounded(10)))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Message, Named, State};

    #[test]
    fn destructive_actions_require_a_matching_confirmation() {
        for action in [Action::Logout, Action::Restart, Action::Shutdown] {
            let mut state = State::default();
            assert_eq!(state.update(Message::Choose(action)).units(), 0);
            assert_eq!(state.confirm, Some(action));
            assert_eq!(state.update(Message::Key(Named::Enter)).units(), 0);
            assert_eq!(state.update(Message::Confirm(Action::Lock)).units(), 0);
            let _ = state.update(Message::Cancel);
            assert_eq!(state.update(Message::Confirm(action)).units(), 0);
            let _ = state.update(Message::Choose(action));
            // Inspect the task without polling it or issuing a real system request.
            assert_eq!(state.update(Message::Confirm(action)).units(), 1);
            assert_eq!(state.update(Message::Confirm(action)).units(), 0);
        }
    }

    #[test]
    fn lock_is_immediate_and_failed_requests_allow_retry() {
        let mut state = State::default();
        assert_eq!(state.update(Message::Choose(Action::Lock)).units(), 1);
        assert_eq!(state.update(Message::Choose(Action::Lock)).units(), 0);
        let _ = state.update(Message::Finished(Err("Unavailable".into())));
        assert_eq!(state.error.as_deref(), Some("Unavailable"));
        assert_eq!(state.update(Message::Choose(Action::Lock)).units(), 1);
    }
}
