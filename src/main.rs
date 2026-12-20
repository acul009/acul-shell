#![forbid(unsafe_code)]

mod bar;
mod ipc;
mod launcher;
mod tray;
mod workspaces;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use iced::widget::{container, mouse_area, opaque, pin, responsive, space, stack};
use iced::{Color, Element, Subscription, Task, Theme, theme, window};
use iced::{event, keyboard};
use iced_exwlshell::reexport::{Anchor, KeyboardInteractivity, Layer, LayerSize};
use iced_exwlshell::reexport::{NewLayerShellSettings, OutputOption};
use iced_exwlshell::settings::{ExWlSettings, LayerShellSettings, StartMode};
use iced_exwlshell::to_exwlshell_message;
use iced_wayland_subscriber::shell::{self, ShellEvent};
use system_tray::client::{ActivateRequest, Client};
use tray::menu;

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
        move || Shell::new(events.clone()),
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
    tray: Option<Arc<Client>>,
    items: Vec<tray::Item>,
    menu: Option<menu::State>,
    pending_menu: Option<window::Id>,
    cancelled: HashSet<window::Id>,
    resolving: Option<window::Id>,
    launcher: Option<Launcher>,
    apps: launcher::State,
}

struct Launcher {
    id: window::Id,
    output: bar::Output,
    opened: bool,
}

fn overlay(id: window::Id, output: String, namespace: &str) -> Task<Message> {
    let settings = NewLayerShellSettings {
        layer: Layer::Overlay,
        size: LayerSize::FILL,
        anchor: Anchor::all(),
        exclusive_zone: Some(-1),
        output_option: OutputOption::OutputName(output),
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        namespace: Some(namespace.into()),
        ..Default::default()
    };
    Task::done(Message::NewLayerShell { settings, id })
}

async fn focused_output() -> Option<String> {
    let request = tokio::task::spawn_blocking(|| {
        niri_ipc::socket::Socket::connect()?.send(niri_ipc::Request::FocusedOutput)
    });
    match tokio::time::timeout(Duration::from_secs(2), request).await {
        Ok(Ok(Ok(Ok(niri_ipc::Response::FocusedOutput(output))))) => output.map(|o| o.name),
        result => {
            eprintln!("Could not determine focused output: {result:?}");
            None
        }
    }
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
enum Message {
    Quit,
    Show,
    Hide,
    Toggle,
    Target(window::Id, Option<String>),
    CatalogLoaded(launcher::Scan),
    Launcher(window::Id, launcher::Message),
    LauncherTimeout(window::Id),
    CloseLauncher(window::Id),
    Unfocused(window::Id),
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
    Tray(Option<Arc<Client>>, Vec<tray::Item>),
    Activate(ActivateRequest),
    OpenMenu(window::Id, String),
    MenuTimeout(window::Id),
    Menu(window::Id, menu::Message),
    CloseMenu(window::Id),
    Done,
}

impl Shell {
    fn new(events: shell::ShellReceiver) -> Self {
        Self {
            events,
            tray: None,
            items: Vec::new(),
            menu: None,
            pending_menu: None,
            cancelled: HashSet::new(),
            resolving: None,
            launcher: None,
            apps: launcher::State::default(),
            bars: HashMap::new(),
            workspaces: Vec::new(),
            clock: bar::now(),
        }
    }

    fn subscription(&self, listener: ipc::Listener) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run_with(listener, ipc::listen),
            Subscription::run(workspaces::listen),
            Subscription::run(tray::listen),
            event::listen_with(|event, _, source| match event {
                iced::Event::Window(window::Event::Unfocused) => Some(Message::Unfocused(source)),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::CloseLauncher(source)),
                _ => None,
            }),
            self.menu.as_ref().map_or_else(Subscription::none, |menu| {
                let id = menu.id;
                event::listen_with(|event, _, source| match event {
                    iced::Event::Keyboard(keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(key),
                        ..
                    }) => Some((source, key)),
                    _ => None,
                })
                .with(id)
                .filter_map(|(id, (source, key))| {
                    (source == id).then_some(Message::Menu(id, menu::Message::Key(key)))
                })
            }),
            Subscription::run(bar::clock).map(Message::Clock),
            self.events.listen().filter_map(|event| match event {
                ShellEvent::NewShell(info) => match info.shell {
                    shell::ShellType::LayerShell => Some(Message::Opened(info.window)),
                    _ => None,
                },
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

    fn open_menu(&mut self, parent: window::Id, address: String) -> Task<Message> {
        if self.launcher.is_some() || self.resolving.is_some() {
            return Task::none();
        }
        if self.menu.is_some() {
            return self.close_menu();
        }
        let Some(client) = self.tray.clone() else {
            return Task::none();
        };
        let Some(item) = self.items.iter().find(|item| item.address == address) else {
            return Task::none();
        };
        let Some(path) = item.path.clone() else {
            return Task::none();
        };
        let id = window::Id::unique();
        let state = menu::State::new(id, parent, address, path, item.menu.clone());
        let Some(output) = self
            .bars
            .get(&parent)
            .and_then(|bar| bar.output.as_ref())
            .and_then(|output| output.name.clone())
        else {
            return Task::none();
        };
        let notify = state.start(client);
        self.menu = Some(state);
        self.pending_menu = Some(id);
        let create = overlay(id, output, "acul-shell-menu");
        Task::batch([
            create,
            notify,
            Task::perform(
                async { tokio::time::sleep(Duration::from_secs(2)).await },
                move |_| Message::MenuTimeout(id),
            ),
        ])
    }

    fn close_menu(&mut self) -> Task<Message> {
        let Some(menu) = self.menu.take() else {
            return Task::none();
        };
        if let Some(id) = self.pending_menu.take() {
            // A cancelled creation may still report NewShell after close.
            self.cancelled.insert(id);
        }
        window::close(menu.id)
    }

    fn show_launcher(&mut self) -> Task<Message> {
        if self.launcher.is_some() || self.resolving.is_some() {
            return Task::none();
        }
        let close = self.close_menu();
        let id = window::Id::unique();
        self.resolving = Some(id);
        let target = self
            .workspaces
            .iter()
            .find(|w| w.is_focused)
            .and_then(|w| w.output.clone());
        let resolve = match target {
            Some(output) if self.output(&output).is_some() => {
                Task::done(Message::Target(id, Some(output)))
            }
            _ => Task::perform(focused_output(), move |output| Message::Target(id, output)),
        };
        close.chain(resolve)
    }

    fn output(&self, name: &str) -> Option<&bar::Output> {
        self.bars
            .values()
            .filter_map(|bar| bar.output.as_ref())
            .find(|output| output.name.as_deref() == Some(name))
    }

    fn open_launcher(&mut self, id: window::Id, name: Option<String>) -> Task<Message> {
        if self.resolving != Some(id) {
            return Task::none();
        }
        self.resolving = None;
        let Some(name) = name else {
            return Task::none();
        };
        let Some(output) = self.output(&name).cloned() else {
            return Task::none();
        };
        let scan = self.apps.open();
        self.launcher = Some(Launcher {
            id,
            output,
            opened: false,
        });
        Task::batch([
            overlay(id, name, "acul-shell-launcher"),
            scan,
            Task::perform(
                async { tokio::time::sleep(Duration::from_secs(2)).await },
                move |_| Message::LauncherTimeout(id),
            ),
        ])
    }

    fn hide_launcher(&mut self) -> Task<Message> {
        self.resolving = None;
        let Some(launcher) = self.launcher.take() else {
            return Task::none();
        };
        if !launcher.opened {
            self.cancelled.insert(launcher.id);
        }
        window::close(launcher.id)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Quit => return iced::exit(),
            Message::Toggle if self.launcher.is_some() || self.resolving.is_some() => {
                return self.hide_launcher();
            }
            Message::Show | Message::Toggle => return self.show_launcher(),
            Message::Hide => return self.hide_launcher(),
            Message::Target(id, name) => return self.open_launcher(id, name),
            Message::CatalogLoaded(result) => self.apps.loaded(result),
            Message::Launcher(id, message) => {
                if self.launcher.as_ref().is_some_and(|l| l.id == id) {
                    return self.apps.update(id, message);
                }
            }
            Message::Unfocused(id) if self.menu.as_ref().is_some_and(|menu| menu.id == id) => {
                return self.close_menu();
            }
            Message::Unfocused(id) | Message::CloseLauncher(id) => {
                if self.launcher.as_ref().is_some_and(|l| l.id == id) {
                    return self.hide_launcher();
                }
            }
            Message::LauncherTimeout(id) => {
                if self
                    .launcher
                    .as_ref()
                    .is_some_and(|l| l.id == id && !l.opened)
                {
                    return self.hide_launcher();
                }
            }
            Message::Workspaces(workspaces) => self.workspaces = workspaces,
            Message::Focus(id) => {
                return Task::perform(workspaces::focus(id), |_| Message::FocusRequested);
            }
            Message::FocusRequested | Message::Done => {}
            Message::Tray(client, items) => {
                self.tray = client;
                self.items = items;
                if let Some(menu) = self.menu.as_mut() {
                    let Some(item) = self.items.iter().find(|item| {
                        item.address == menu.address && item.path.as_ref() == Some(&menu.path)
                    }) else {
                        return self.close_menu();
                    };
                    menu.refresh(item.menu.clone());
                }
            }
            Message::Activate(request) => {
                if let Some(client) = self.tray.clone() {
                    return tray::activate(client, request);
                }
            }
            Message::OpenMenu(parent, address) => return self.open_menu(parent, address),
            Message::MenuTimeout(id) => {
                if self.pending_menu == Some(id) {
                    return self.close_menu();
                }
            }
            Message::Menu(id, message) => {
                if let Some(menu) = self.menu.as_mut().filter(|menu| menu.id == id)
                    && let Some(client) = self.tray.clone()
                {
                    return menu.update(message, client);
                }
            }
            Message::CloseMenu(id) => {
                if self.menu.as_ref().is_some_and(|menu| menu.id == id) {
                    return self.close_menu();
                }
            }
            Message::Clock(clock) => self.clock = clock,
            Message::Opened(id) => {
                if self.cancelled.remove(&id) {
                    return window::close(id);
                }
                if let Some(launcher) = self.launcher.as_mut().filter(|l| l.id == id) {
                    launcher.opened = true;
                    return launcher::focus();
                }
                if self.menu.as_ref().is_some_and(|menu| menu.id == id) {
                    self.pending_menu = None;
                } else {
                    self.bars.entry(id).or_default();
                }
            }
            Message::Closed(id) => {
                self.cancelled.remove(&id);
                self.bars.remove(&id);
                if self.launcher.as_ref().is_some_and(|l| l.id == id) {
                    self.launcher = None;
                }
                if let Some(menu) = &self.menu {
                    if menu.parent == id {
                        return self.close_menu();
                    }
                    if menu.id == id {
                        self.pending_menu = None;
                        self.menu = None;
                    }
                }
            }
            Message::Associated(id, output) => {
                if let Some(launcher) = self.launcher.as_mut().filter(|l| l.id == id) {
                    if output.as_ref().is_none_or(|o| {
                        o.id != launcher.output.id || o.name != launcher.output.name
                    }) {
                        return self.hide_launcher();
                    }
                    return Task::none();
                }
                if let Some(menu) = &self.menu
                    && menu.id == id
                {
                    let parent = self
                        .bars
                        .get(&menu.parent)
                        .and_then(|bar| bar.output.as_ref());
                    if output.as_ref().map(|o| o.id) != parent.map(|o| o.id) {
                        return self.close_menu();
                    }
                }
                if let Some(state) = self.bars.get_mut(&id) {
                    let changed =
                        state.output.as_ref().map(|o| o.id) != output.as_ref().map(|o| o.id);
                    state.output = output;
                    if changed && self.menu.as_ref().is_some_and(|menu| menu.parent == id) {
                        return self.close_menu();
                    }
                }
            }
            Message::Updated(output) => {
                for state in self.bars.values_mut().filter(|state| state.on(output.id)) {
                    state.output = Some(output.clone());
                }
            }
            Message::Removed(id) => {
                let close = self
                    .menu
                    .as_ref()
                    .and_then(|menu| self.bars.get(&menu.parent))
                    .is_some_and(|bar| bar.on(id));
                for state in self.bars.values_mut().filter(|state| state.on(id)) {
                    state.output = None;
                }
                if self.launcher.as_ref().is_some_and(|l| l.output.id == id) {
                    return self.hide_launcher();
                }
                if close {
                    return self.close_menu();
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
        if self.launcher.as_ref().is_some_and(|l| l.id == id) {
            let backdrop = mouse_area(space().width(iced::Fill).height(iced::Fill))
                .on_press(Message::CloseLauncher(id))
                .on_right_press(Message::CloseLauncher(id))
                .on_middle_press(Message::CloseLauncher(id));
            let panel = container(opaque(self.apps.view(id)))
                .padding([48, 16])
                .center(iced::Fill);
            return stack![backdrop, panel].into();
        }
        if let Some(menu) = self.menu.as_ref().filter(|menu| menu.id == id) {
            let icon = self
                .items
                .iter()
                .position(|item| item.address == menu.address)
                .and_then(|index| self.bars.get(&menu.parent)?.icon_x(index));
            return responsive(move |size| {
                let width = size.width.min(280.);
                let y = size.height.min(bar::HEIGHT as f32);
                let height = (size.height - y).min(menu.height() as f32);
                let right = icon.map_or(size.width, |x| x as f32 + 20.);
                let x = (right - width).clamp(0., size.width - width);
                let backdrop = mouse_area(space().width(iced::Fill).height(iced::Fill))
                    .on_press(Message::CloseMenu(id))
                    .on_right_press(Message::CloseMenu(id))
                    .on_middle_press(Message::CloseMenu(id));
                let panel = opaque(
                    container(menu.view())
                        .width(width)
                        .height(height)
                        .clip(true),
                );
                stack![backdrop, pin(panel).x(x).y(y)].into()
            })
            .into();
        }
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
            &self.items,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_output() -> Shell {
        let mut shell = Shell::new(shell::channel().1);
        let bar = window::Id::unique();
        let _ = shell.update(Message::Opened(bar));
        let _ = shell.update(Message::Associated(
            bar,
            Some(bar::Output {
                id: 7,
                name: Some("DP-1".into()),
            }),
        ));
        shell
    }

    #[test]
    fn repeated_controls_cancel_old_queries_and_pending_surfaces() {
        let mut shell = with_output();
        let _ = shell.update(Message::Show);
        let old = shell.resolving.expect("query started");
        let _ = shell.update(Message::Show);
        assert_eq!(shell.resolving, Some(old));
        let _ = shell.update(Message::Toggle);
        assert_eq!(shell.resolving, None);
        let _ = shell.update(Message::Toggle);
        let id = shell.resolving.expect("second query started");
        let _ = shell.update(Message::Target(old, Some("DP-1".into())));
        assert_eq!(shell.resolving, Some(id));
        assert!(shell.launcher.is_none());
        let _ = shell.update(Message::Target(id, Some("DP-1".into())));
        assert_eq!(shell.launcher.as_ref().map(|l| l.id), Some(id));
        let _ = shell.update(Message::Hide);
        let _ = shell.update(Message::Hide);
        let _ = shell.update(Message::Opened(id));
        assert!(shell.launcher.is_none());
        assert_eq!(shell.bars.len(), 1);
    }

    #[test]
    fn misrouted_launcher_and_removed_target_close_only_the_overlay() {
        let mut shell = with_output();
        for event in [
            Some(bar::Output {
                id: 8,
                name: Some("DP-2".into()),
            }),
            None,
        ] {
            let _ = shell.update(Message::Show);
            let id = shell.resolving.expect("query started");
            let _ = shell.update(Message::Target(id, Some("DP-1".into())));
            let _ = shell.update(Message::Opened(id));
            let _ = shell.update(Message::LauncherTimeout(id));
            let _ = shell.update(Message::CloseLauncher(window::Id::unique()));
            assert!(shell.launcher.as_ref().is_some_and(|l| l.opened));
            if let Some(output) = event {
                let _ = shell.update(Message::Associated(id, Some(output)));
            } else {
                let _ = shell.update(Message::Removed(7));
            }
            assert!(shell.launcher.is_none());
            assert_eq!(shell.bars.len(), 1);
        }
    }

    #[test]
    fn replay_and_output_changes_leave_other_bars_intact() {
        let mut shell = Shell::new(shell::channel().1);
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

    #[test]
    fn only_losing_focus_on_the_current_menu_closes_it() {
        let mut shell = with_output();
        let parent = *shell.bars.keys().next().expect("bar");
        let id = window::Id::unique();
        shell.menu = Some(menu::State::new(
            id,
            parent,
            "app".into(),
            "/Menu".into(),
            None,
        ));
        let _ = shell.update(Message::Unfocused(parent));
        let _ = shell.update(Message::Unfocused(window::Id::unique()));
        assert!(shell.menu.is_some());
        let _ = shell.update(Message::Unfocused(id));
        assert!(shell.menu.is_none());
        assert!(shell.bars.contains_key(&parent));
    }

    #[test]
    fn overlay_ignores_stale_events_and_closes_with_parent() {
        let mut shell = Shell::new(shell::channel().1);
        let parent = window::Id::unique();
        let previous = window::Id::unique();
        let current = window::Id::unique();
        let _ = shell.update(Message::Opened(parent));
        shell.menu = Some(menu::State::new(
            current,
            parent,
            "app".into(),
            "/Menu".into(),
            None,
        ));
        shell.pending_menu = Some(current);
        shell.cancelled.insert(previous);
        for event in [
            Message::Opened(previous),
            Message::MenuTimeout(previous),
            Message::CloseMenu(previous),
            Message::Closed(previous),
        ] {
            let _ = shell.update(event);
        }
        assert_eq!(shell.pending_menu, Some(current));
        let _ = shell.update(Message::Opened(current));
        let _ = shell.update(Message::MenuTimeout(current));
        assert!(shell.pending_menu.is_none());
        assert_eq!(shell.menu.as_ref().map(|m| m.id), Some(current));
        assert_eq!(shell.bars.len(), 1);
        let _ = shell.update(Message::Closed(parent));
        assert!(shell.menu.is_none());
    }
}
