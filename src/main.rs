#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod allocator;
mod background;
mod bar;
mod calendar;
mod config;
mod controls;
mod export;
mod ipc;
mod launcher;
mod network;
mod niri;
mod notifications;
mod palette;
mod picture;
mod session;
mod sky;
mod sound;
mod stars;
mod tray;
mod workspaces;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use iced::widget::{container, mouse_area, opaque, pin, responsive, space, stack};
use iced::{Color, Element, Subscription, Task, theme, window};
use iced::{event, keyboard};
use iced_exwlshell::redraw::Scope;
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
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    allocator::configure();
    let (_guard, listener) = ipc::bind().map_err(Error::Bind)?;
    let (shell_broadcast, events) = shell::channel();
    iced_exwlshell::daemon(
        move || Shell::new(events.clone()),
        || String::from("acul-shell"),
        Shell::update,
        Shell::view,
    )
    .theme(Shell::theme)
    .redraw_scope(|message| match message {
        Message::Frame(id, _) => Scope::Window(*id),
        _ => Scope::All,
    })
    .style(|_, _| theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: palette::TEXT,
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
    background: background::State,
    exports: export::State,
    settings: config::Settings,
    events: shell::ShellReceiver,
    bars: HashMap<window::Id, bar::State>,
    clock: bar::Clock,
    sky: sky::Today,
    workspaces: workspaces::Snapshot,
    tray: Option<Arc<Client>>,
    items: Vec<tray::Item>,
    toasts: notifications::toasts::State,
    network: network::State,
    sound: sound::State,
    notices: Arc<notifications::Snapshot>,
    notification_client: Option<notifications::Client>,
    menu: Option<Popup>,
    cancelled: HashSet<window::Id>,
    resolving: Option<window::Id>,
    launcher: Option<Launcher>,
    apps: launcher::State,
}

struct Popup {
    id: window::Id,
    parent: window::Id,
    opened: bool,
    associated: bool,
    content: Content,
}

#[derive(Debug, Clone)]
enum Menu {
    Tray(String),
    Notifications,
    Sound,
    Network,
    Session,
    Calendar,
}

enum Content {
    Calendar(calendar::State),
    Notifications,
    Sound,
    Network,
    Tray(menu::State),
    Session(session::State),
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
    Task::batch([
        Task::done(Message::NewLayerShell { settings, id }),
        Task::perform(
            async { tokio::time::sleep(Duration::from_secs(2)).await },
            move |_| Message::OverlayTimeout(id),
        ),
    ])
}

fn control_panel(
    id: window::Id,
    offset: f32,
    stars: config::Stars,
    content: Element<'_, Message>,
) -> Element<'_, Message> {
    let panel = container(opaque(stars::panel(stars, content)))
        .padding(
            iced::Padding::new(4.)
                .top(bar::HEIGHT as f32 + 6.)
                .right(offset),
        )
        .align_right(iced::Fill);
    stack![backdrop(Message::ClosePopup(id)), panel].into()
}

fn backdrop(close: Message) -> Element<'static, Message> {
    mouse_area(space().width(iced::Fill).height(iced::Fill))
        .on_press(close.clone())
        .on_right_press(close.clone())
        .on_middle_press(close)
        .into()
}

// A timed-out socket call may still be blocking in the worker.
static FOCUS_QUERY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

async fn focused_output() -> Option<String> {
    let permit = FOCUS_QUERY.try_acquire().ok()?;
    let request = tokio::task::spawn_blocking(move || {
        let _permit = permit;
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
    Background(background::Message),
    Export(export::Message),
    Settings(config::Settings),
    Command(ipc::Command),
    Target(window::Id, Option<String>),
    CatalogLoaded(launcher::Scan),
    Launcher(window::Id, launcher::Message),
    OverlayTimeout(window::Id),
    Unfocused(window::Id),
    Workspaces(workspaces::Snapshot),
    Focus(u64),
    Clock(chrono::DateTime<chrono::Local>),
    Frame(window::Id, Instant),
    Opened(window::Id),
    Closed(window::Id),
    Associated(window::Id, Option<bar::Output>),
    Updated(bar::Output),
    Removed(u32),
    Measured(window::Id, bar::Measurement),
    Tray(Option<Arc<Client>>, Vec<tray::Item>),
    Activate(ActivateRequest),
    OpenMenu(window::Id, Menu),
    Network(network::Message),
    Sound(sound::Message),
    SoundMenu(window::Id, sound::Message),
    Notices(notifications::Event),
    ToastTarget(window::Id, Option<String>),
    Toast(window::Id, notifications::Command),
    Notification(window::Id, notifications::Command),
    Calendar(window::Id, calendar::Message),
    Session(window::Id, session::Message),
    ClosePopup(window::Id),
    Menu(window::Id, menu::Message),
    Done,
}

impl Shell {
    fn new(events: shell::ShellReceiver) -> Self {
        let now = chrono::Local::now();
        Self {
            settings: config::Settings::default(),
            background: background::State::default(),
            exports: export::State::default(),
            events,
            tray: None,
            items: Vec::new(),
            toasts: Default::default(),
            network: Default::default(),
            sound: Default::default(),
            notices: Arc::default(),
            notification_client: None,
            menu: None,
            cancelled: HashSet::new(),
            resolving: None,
            launcher: None,
            apps: launcher::State::default(),
            bars: HashMap::new(),
            workspaces: workspaces::Snapshot::default(),
            clock: bar::format_clock(now.naive_local()),
            sky: sky::Today::new(now, None),
        }
    }

    fn theme(&self, _id: window::Id) -> iced::Theme {
        self.background.presentation().theme()
    }

    fn network_menu(&self) -> Option<window::Id> {
        self.menu
            .as_ref()
            .filter(|popup| {
                matches!(popup.content, Content::Network) && popup.opened && popup.associated
            })
            .map(|p| p.id)
    }

    fn subscription(&self, listener: ipc::Listener) -> Subscription<Message> {
        let moving_bars = self
            .bars
            .iter()
            .filter_map(|(&id, bar)| bar.animating().then_some(id));
        let launcher = self
            .launcher
            .as_ref()
            .filter(|_| self.apps.animating())
            .map(|l| l.id);
        let frames = moving_bars
            .chain(launcher)
            .chain(self.background.animating())
            .chain(self.toasts.animating())
            .map(|id| {
                iced::time::every(Duration::from_millis(16))
                    .with(id)
                    .map(|(id, now)| Message::Frame(id, now))
            });
        Subscription::batch([
            Subscription::batch(frames),
            self.network
                .subscription(self.network_menu())
                .map(Message::Network),
            Subscription::run(sound::listen).map(Message::Sound),
            Subscription::run(notifications::listen).map(Message::Notices),
            Subscription::run(config::listen).map(Message::Settings),
            if self.settings.background().is_some() {
                iced::time::every(Duration::from_secs(1))
                    .map(|_| Message::Background(background::Message::Poll))
            } else {
                Subscription::none()
            },
            Subscription::run_with(listener, ipc::listen).map(Message::Command),
            Subscription::run(workspaces::listen).map(Message::Workspaces),
            Subscription::run(tray::listen),
            event::listen_with(|event, _, source| match event {
                iced::Event::Window(window::Event::Unfocused) => Some(Message::Unfocused(source)),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::Launcher(source, launcher::Message::Close)),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key:
                        keyboard::Key::Named(
                            keyboard::key::Named::ArrowUp | keyboard::key::Named::ArrowLeft,
                        ),
                    modifiers,
                    ..
                }) if modifiers.is_empty() => {
                    Some(Message::Launcher(source, launcher::Message::Previous))
                }
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key:
                        keyboard::Key::Named(
                            keyboard::key::Named::ArrowDown | keyboard::key::Named::ArrowRight,
                        ),
                    modifiers,
                    ..
                }) if modifiers.is_empty() => {
                    Some(Message::Launcher(source, launcher::Message::Next))
                }
                _ => None,
            }),
            self.menu.as_ref().map_or_else(Subscription::none, |menu| {
                let keys = event::listen_with(|event, _, source| match event {
                    iced::Event::Keyboard(keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(key),
                        ..
                    }) => Some((source, key)),
                    _ => None,
                })
                .with(menu.id)
                .filter_map(|(id, (source, key))| (id == source).then_some((id, key)));
                match menu.content {
                    Content::Network | Content::Sound | Content::Notifications => {
                        keys.filter_map(|(id, key)| {
                            (key == keyboard::key::Named::Escape).then_some(Message::ClosePopup(id))
                        })
                    }
                    Content::Session(_) => {
                        keys.map(|(id, key)| Message::Session(id, session::Message::Key(key)))
                    }
                    Content::Tray(_) => {
                        keys.map(|(id, key)| Message::Menu(id, menu::Message::Key(key)))
                    }
                    Content::Calendar(_) => keys.filter_map(|(id, key)| match key {
                        keyboard::key::Named::Escape => Some(Message::ClosePopup(id)),
                        _ => calendar::key(key).map(|message| Message::Calendar(id, message)),
                    }),
                }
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

    fn open_menu(&mut self, parent: window::Id, request: Menu) -> Task<Message> {
        if self.launcher.is_some() || self.resolving.is_some() {
            return Task::none();
        }
        if self.menu.is_some() {
            return self.close_menu();
        }
        let Some(output) = self
            .bars
            .get(&parent)
            .and_then(|bar| bar.output.as_ref())
            .and_then(|output| output.name.clone())
        else {
            return Task::none();
        };
        let id = window::Id::unique();
        let (content, notify) = match request {
            Menu::Tray(address) => {
                let Some(client) = self.tray.clone() else {
                    return Task::none();
                };
                let Some(item) = self.items.iter().find(|item| item.address == address) else {
                    return Task::none();
                };
                let Some(path) = item.path.clone() else {
                    return Task::none();
                };
                let state = menu::State::new(address, path, item.menu.clone());
                let notify = state
                    .start(client)
                    .map(move |message| Message::Menu(id, message));
                (Content::Tray(state), notify)
            }
            Menu::Calendar => {
                let now = chrono::Local::now();
                self.refresh_clock(now);
                (
                    Content::Calendar(calendar::State::new(now.date_naive())),
                    Task::none(),
                )
            }
            Menu::Network => (Content::Network, Task::none()),
            Menu::Sound => (Content::Sound, Task::none()),
            Menu::Notifications => (Content::Notifications, Task::none()),
            Menu::Session => (Content::Session(session::State::default()), Task::none()),
        };
        self.menu = Some(Popup {
            id,
            parent,
            opened: false,
            associated: false,
            content,
        });
        Task::batch([
            self.toasts.suppress(&mut self.cancelled),
            overlay(id, output, "acul-shell-menu"),
            notify,
        ])
    }

    fn read_notifications(&self) {
        if let Some(client) = &self.notification_client
            && self.menu.as_ref().is_some_and(|popup| {
                popup.opened && popup.associated && matches!(popup.content, Content::Notifications)
            })
        {
            let keys: Vec<_> = self
                .notices
                .items
                .iter()
                .filter(|item| item.unread)
                .map(|item| item.key)
                .collect();
            if !keys.is_empty() {
                client.send(notifications::Command::Read(keys));
            }
        }
    }

    fn close_menu(&mut self) -> Task<Message> {
        let Some(menu) = self.menu.take() else {
            return Task::none();
        };
        if !menu.opened {
            // A cancelled creation may still report NewShell after close.
            self.cancelled.insert(menu.id);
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
        let target = self.workspaces.focused_output();
        let resolve = match target {
            Some(output) if self.output(output).is_some() => {
                Task::done(Message::Target(id, Some(output.to_owned())))
            }
            _ => Task::perform(focused_output(), move |output| Message::Target(id, output)),
        };
        Task::batch([
            self.toasts.suppress(&mut self.cancelled),
            close.chain(resolve),
        ])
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
        let scan = self.apps.open().map(Message::CatalogLoaded);
        self.launcher = Some(Launcher {
            id,
            output,
            opened: false,
        });
        Task::batch([overlay(id, name, "acul-shell-launcher"), scan])
    }

    fn hide_launcher(&mut self) -> Task<Message> {
        self.apps.reset_motion();
        self.resolving = None;
        let Some(launcher) = self.launcher.take() else {
            return Task::none();
        };
        if !launcher.opened {
            self.cancelled.insert(launcher.id);
        }
        window::close(launcher.id)
    }

    fn sync_outputs(&mut self) -> Task<Message> {
        let outputs = self
            .bars
            .values()
            .filter_map(|bar| {
                let output = bar.output.as_ref()?;
                Some((output.id, output.name.clone()?))
            })
            .collect::<Vec<_>>();
        let settings = self.settings.background();
        let surfaces = self
            .background
            .sync(settings, &outputs, &mut self.cancelled);
        if self.settings.exports_enabled() {
            Task::batch([surfaces, self.sync_colors()])
        } else {
            surfaces
        }
    }

    fn sync_colors(&mut self) -> Task<Message> {
        let accent = self.background.presentation().scheme();
        self.exports
            .sync(&self.settings, accent)
            .map(Message::Export)
    }

    fn refresh_clock(&mut self, now: chrono::DateTime<chrono::Local>) {
        self.clock = bar::format_clock(now.naive_local());
        self.sky.refresh(now, self.settings.location());
        if let Some(Popup {
            content: Content::Calendar(state),
            ..
        }) = self.menu.as_mut()
        {
            state.refresh(now.date_naive());
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Export(message) => return self.exports.update(message).map(Message::Export),
            Message::Background(background::Message::Poll) => return self.sync_outputs(),
            Message::Background(message) => {
                let task = self.background.update(message).map(Message::Background);
                return Task::batch([task, self.sync_colors()]);
            }
            Message::Settings(settings) => {
                self.settings = settings;
                self.refresh_clock(chrono::Local::now());
                return Task::batch([self.sync_outputs(), self.sync_colors()]);
            }
            Message::Command(ipc::Command::Quit) => return iced::exit(),
            Message::Command(ipc::Command::TOGGLE)
                if self.launcher.is_some() || self.resolving.is_some() =>
            {
                return self.hide_launcher();
            }
            Message::Command(ipc::Command::SHOW) | Message::Command(ipc::Command::TOGGLE) => {
                return self.show_launcher();
            }
            Message::Command(ipc::Command::HIDE) => return self.hide_launcher(),
            Message::Target(id, name) => return self.open_launcher(id, name),
            Message::CatalogLoaded(result) => self.apps.loaded(result),
            Message::Launcher(id, message) => {
                if self.launcher.as_ref().is_some_and(|l| l.id == id) {
                    if matches!(message, launcher::Message::Close) {
                        return self.hide_launcher();
                    }
                    return self
                        .apps
                        .update(message)
                        .map(move |message| Message::Launcher(id, message));
                }
            }
            Message::Unfocused(id) if self.menu.as_ref().is_some_and(|menu| menu.id == id) => {
                return self.close_menu();
            }
            Message::Unfocused(id) => {
                if self.launcher.as_ref().is_some_and(|l| l.id == id) {
                    return self.hide_launcher();
                }
            }
            Message::Network(message) => {
                return self
                    .network
                    .update(message, self.network_menu())
                    .map(Message::Network);
            }
            Message::Sound(message) => self.sound.update(message),
            Message::SoundMenu(id, message) => {
                if self
                    .menu
                    .as_ref()
                    .is_some_and(|p| p.id == id && matches!(p.content, Content::Sound))
                {
                    self.sound.update(message);
                }
            }
            Message::Notices(event) => {
                let blocked =
                    self.menu.is_some() || self.launcher.is_some() || self.resolving.is_some();
                let task = self.toasts.sync(&event, blocked, &mut self.cancelled);
                self.notices = event.snapshot;
                self.notification_client = Some(event.client);
                self.read_notifications();
                return task;
            }
            Message::ToastTarget(id, name) => {
                let output = name
                    .as_deref()
                    .and_then(|name| self.output(name))
                    .or_else(|| {
                        self.bars
                            .values()
                            .filter_map(|bar| bar.output.as_ref())
                            .filter(|output| output.name.is_some())
                            .min_by_key(|output| output.id)
                    })
                    .cloned();
                return self.toasts.target(id, output.as_ref(), &mut self.cancelled);
            }
            Message::Toast(id, command) => self.toasts.action(id, command),
            Message::OverlayTimeout(id) => {
                if self.toasts.owns(id) {
                    return self.toasts.timeout(id, &mut self.cancelled);
                }
                if self
                    .launcher
                    .as_ref()
                    .is_some_and(|l| l.id == id && !l.opened)
                {
                    return self.hide_launcher();
                }
                if self
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.id == id && !menu.opened)
                {
                    return self.close_menu();
                }
            }
            Message::Workspaces(workspaces) => {
                let now = Instant::now();
                for bar in self.bars.values_mut() {
                    let name = bar
                        .output
                        .as_ref()
                        .and_then(|output| output.name.as_deref());
                    bar.transition(
                        self.workspaces.for_output(name),
                        workspaces.for_output(name),
                        now,
                    );
                }
                self.workspaces = workspaces;
            }
            Message::Focus(id) => {
                return Task::perform(workspaces::focus(id), |_| Message::Done);
            }
            Message::Done => {}
            Message::Tray(client, items) => {
                self.tray = client;
                self.items = items;
                if let Some(Popup {
                    content: Content::Tray(menu),
                    ..
                }) = self.menu.as_mut()
                {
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
            Message::Calendar(id, message) => {
                if let Some(Popup {
                    content: Content::Calendar(state),
                    ..
                }) = self.menu.as_mut().filter(|popup| popup.id == id)
                {
                    state.update(message);
                }
            }
            Message::Session(id, message) => {
                if let Some(Popup {
                    content: Content::Session(state),
                    ..
                }) = self.menu.as_mut().filter(|popup| popup.id == id)
                {
                    if matches!(
                        message,
                        session::Message::Key(keyboard::key::Named::Escape)
                            | session::Message::Finished(Ok(()))
                    ) {
                        return self.close_menu();
                    }
                    return state
                        .update(message)
                        .map(move |message| Message::Session(id, message));
                }
            }
            Message::Notification(id, command) => {
                if let Some(client) = &self.notification_client
                    && self.menu.as_ref().is_some_and(|popup| {
                        popup.id == id && matches!(popup.content, Content::Notifications)
                    })
                {
                    client.send(command);
                }
            }
            Message::OpenMenu(parent, request) => return self.open_menu(parent, request),
            Message::ClosePopup(id) | Message::Menu(id, menu::Message::Close) => {
                if self.menu.as_ref().is_some_and(|menu| menu.id == id) {
                    return self.close_menu();
                }
            }
            Message::Menu(id, message) => {
                if let Some(Popup {
                    content: Content::Tray(menu),
                    ..
                }) = self.menu.as_mut().filter(|menu| menu.id == id)
                    && let Some(client) = self.tray.clone()
                {
                    return menu
                        .update(message, client)
                        .map(move |message| Message::Menu(id, message));
                }
            }
            Message::Clock(now) => self.refresh_clock(now),
            Message::Frame(id, now) => {
                if self.toasts.owns(id) {
                    return self.toasts.tick(id, now);
                }
                if let Some(bar) = self.bars.get_mut(&id) {
                    bar.tick(now);
                } else if self
                    .launcher
                    .as_ref()
                    .is_some_and(|launcher| launcher.id == id)
                {
                    self.apps.tick(now);
                } else {
                    self.background.tick(id, now);
                }
            }
            Message::Opened(id) => {
                if self.toasts.owns(id) {
                    return self.toasts.opened(id);
                }
                if self.background.owns(id) {
                    self.background.opened(id);
                    return Task::none();
                }
                if self.cancelled.remove(&id) {
                    return window::close(id);
                }
                if let Some(launcher) = self.launcher.as_mut().filter(|l| l.id == id) {
                    launcher.opened = true;
                    return launcher::focus();
                }
                if let Some(menu) = self.menu.as_mut().filter(|menu| menu.id == id) {
                    menu.opened = true;
                    self.read_notifications();
                } else {
                    self.bars.entry(id).or_default();
                }
            }
            Message::Closed(id) => {
                if self.toasts.owns(id) {
                    return self.toasts.closed(id);
                }
                if self.background.owns(id) {
                    self.background.closed(id);
                    return Task::none();
                }
                self.cancelled.remove(&id);
                let surfaces = if self.bars.remove(&id).is_some() {
                    self.sync_outputs()
                } else {
                    Task::none()
                };
                if self.launcher.as_ref().is_some_and(|l| l.id == id) {
                    self.launcher = None;
                    self.apps.reset_motion();
                }
                if let Some(menu) = &self.menu {
                    if menu.parent == id {
                        return Task::batch([surfaces, self.close_menu()]);
                    }
                    if menu.id == id {
                        self.menu = None;
                    }
                }
                return surfaces;
            }
            Message::Associated(id, output) => {
                if self.toasts.owns(id) {
                    return self
                        .toasts
                        .associated(id, output.as_ref(), &mut self.cancelled);
                }
                if self.background.owns(id) {
                    return self
                        .background
                        .associated(id, output.as_ref(), &mut self.cancelled);
                }
                if let Some(launcher) = self.launcher.as_mut().filter(|l| l.id == id) {
                    if output.as_ref().is_none_or(|o| {
                        o.id != launcher.output.id || o.name != launcher.output.name
                    }) {
                        return self.hide_launcher();
                    }
                    return Task::none();
                }
                if let Some(menu) = &mut self.menu
                    && menu.id == id
                {
                    let parent = self
                        .bars
                        .get(&menu.parent)
                        .and_then(|bar| bar.output.as_ref());
                    if parent.is_none() || output.as_ref().map(|o| o.id) != parent.map(|o| o.id) {
                        return self.close_menu();
                    }
                    menu.associated = true;
                    self.read_notifications();
                }
                if let Some(state) = self.bars.get_mut(&id) {
                    let changed =
                        state.output.as_ref().map(|o| o.id) != output.as_ref().map(|o| o.id);
                    if changed
                        || state.output.as_ref().map(|o| &o.name)
                            != output.as_ref().map(|o| &o.name)
                    {
                        state.reset_motion();
                    }
                    state.output = output;
                    let surfaces = self.sync_outputs();
                    if changed && self.menu.as_ref().is_some_and(|menu| menu.parent == id) {
                        return Task::batch([surfaces, self.close_menu()]);
                    }
                    return surfaces;
                }
            }
            Message::Updated(output) => {
                for state in self.bars.values_mut().filter(|state| state.on(output.id)) {
                    if state.output.as_ref().is_some_and(|o| o.name != output.name) {
                        state.reset_motion();
                    }
                    state.output = Some(output.clone());
                }
                return self.sync_outputs();
            }
            Message::Removed(id) => {
                let close = self
                    .menu
                    .as_ref()
                    .and_then(|menu| self.bars.get(&menu.parent))
                    .is_some_and(|bar| bar.on(id));
                for state in self.bars.values_mut().filter(|state| state.on(id)) {
                    state.reset_motion();
                    state.output = None;
                }
                let surfaces = Task::batch([
                    self.toasts.removed(id, &mut self.cancelled),
                    self.sync_outputs(),
                ]);
                if self.launcher.as_ref().is_some_and(|l| l.output.id == id) {
                    return Task::batch([surfaces, self.hide_launcher()]);
                }
                if close {
                    return Task::batch([surfaces, self.close_menu()]);
                }
                return surfaces;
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
        if self.toasts.owns(id) {
            return self.toasts.view().map(move |cmd| Message::Toast(id, cmd));
        }
        if self.background.owns(id) {
            return self.background.view(id);
        }
        if self.launcher.as_ref().is_some_and(|l| l.id == id) {
            let backdrop = backdrop(Message::Launcher(id, launcher::Message::Close));
            let dim = container(space())
                .width(iced::Fill)
                .height(iced::Fill)
                .style(|_| container::background(iced::color!(0x0b0c0b, 0.46)));
            let panel = container(opaque(
                self.apps
                    .view(self.settings.stars)
                    .map(move |message| Message::Launcher(id, message)),
            ))
            .padding([48, 16])
            .center(iced::Fill);
            return stack![dim, backdrop, panel].into();
        }
        if let Some(popup) = self.menu.as_ref().filter(|menu| menu.id == id) {
            let menu = match &popup.content {
                Content::Tray(menu) => menu,
                Content::Calendar(state) => {
                    let panel = container(opaque(
                        state
                            .view(&self.sky, self.settings.stars)
                            .map(move |message| Message::Calendar(id, message)),
                    ))
                    .padding(iced::Padding::new(4.).top(bar::HEIGHT as f32 + 6.))
                    .center_x(iced::Fill);
                    return stack![backdrop(Message::ClosePopup(id)), panel].into();
                }
                Content::Notifications => {
                    let center = notifications::center::view(&self.notices)
                        .map(move |command| Message::Notification(id, command));
                    return control_panel(id, 40., self.settings.stars, center);
                }
                Content::Network => {
                    return control_panel(
                        id,
                        68.,
                        self.settings.stars,
                        self.network.view(id).map(Message::Network),
                    );
                }
                Content::Sound => {
                    return control_panel(
                        id,
                        96.,
                        self.settings.stars,
                        self.sound
                            .view()
                            .map(move |msg| Message::SoundMenu(id, msg)),
                    );
                }
                Content::Session(state) => {
                    let panel = container(opaque(
                        state
                            .view(self.settings.stars)
                            .map(move |message| Message::Session(id, message)),
                    ))
                    .padding(iced::Padding::new(4.).top(bar::HEIGHT as f32 + 6.))
                    .align_right(iced::Fill);
                    return stack![backdrop(Message::ClosePopup(id)), panel].into();
                }
            };

            let icon = self
                .items
                .iter()
                .position(|item| item.address == menu.address)
                .and_then(|index| self.bars.get(&popup.parent)?.icon_x(index));
            return responsive(move |size| {
                let width = size.width.min(280.);
                let y = size.height.min(bar::HEIGHT as f32);
                let height = (size.height - y).min(menu.height() as f32);
                let right = icon.map_or(size.width, |x| x as f32 + 20.);
                let x = (right - width).clamp(0., size.width - width);
                let backdrop = backdrop(Message::Menu(id, menu::Message::Close));
                let panel = opaque(
                    container(
                        menu.view(self.settings.stars)
                            .map(move |message| Message::Menu(id, message)),
                    )
                    .width(width)
                    .height(height)
                    .clip(true),
                );
                stack![backdrop, pin(panel).x(x).y(y)].into()
            })
            .into();
        }
        let Some(bar) = self.bars.get(&id) else {
            return space().width(iced::Fill).into();
        };
        let output = bar
            .output
            .as_ref()
            .and_then(|output| output.name.as_deref());
        bar.view(
            id,
            &self.clock,
            self.workspaces.for_output(output),
            &self.items,
            self.sky.moon(),
            controls::view(id, &self.notices, &self.sound, self.network.connected()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn busy_focus_worker_rejects_repeated_queries() {
        let _busy = FOCUS_QUERY.try_acquire().expect("idle worker");
        for _ in 0..100 {
            assert_eq!(focused_output().await, None);
        }
    }

    fn tray_popup(id: window::Id, parent: window::Id) -> Popup {
        Popup {
            id,
            parent,
            opened: false,
            associated: false,
            content: Content::Tray(menu::State::new("app".into(), "/Menu".into(), None)),
        }
    }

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
        let _ = shell.update(Message::Command(ipc::Command::SHOW));
        let old = shell.resolving.expect("query started");
        let _ = shell.update(Message::Command(ipc::Command::SHOW));
        assert_eq!(shell.resolving, Some(old));
        let _ = shell.update(Message::Command(ipc::Command::TOGGLE));
        assert_eq!(shell.resolving, None);
        let _ = shell.update(Message::Command(ipc::Command::TOGGLE));
        let id = shell.resolving.expect("second query started");
        let _ = shell.update(Message::Target(old, Some("DP-1".into())));
        assert_eq!(shell.resolving, Some(id));
        assert!(shell.launcher.is_none());
        let _ = shell.update(Message::Target(id, Some("DP-1".into())));
        assert_eq!(shell.launcher.as_ref().map(|l| l.id), Some(id));
        let _ = shell.update(Message::Command(ipc::Command::HIDE));
        let _ = shell.update(Message::Command(ipc::Command::HIDE));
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
            let _ = shell.update(Message::Command(ipc::Command::SHOW));
            let id = shell.resolving.expect("query started");
            let _ = shell.update(Message::Target(id, Some("DP-1".into())));
            let _ = shell.update(Message::Opened(id));
            let _ = shell.update(Message::OverlayTimeout(id));
            let _ = shell.update(Message::Launcher(
                window::Id::unique(),
                launcher::Message::Close,
            ));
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
        shell.menu = Some(tray_popup(id, parent));
        let _ = shell.update(Message::Unfocused(parent));
        let _ = shell.update(Message::Unfocused(window::Id::unique()));
        assert!(shell.menu.is_some());
        let _ = shell.update(Message::Unfocused(id));
        assert!(shell.menu.is_none());
        assert!(shell.bars.contains_key(&parent));
    }

    #[test]
    fn calendar_opens_on_its_bar_and_closes_on_outside_click() {
        let mut shell = with_output();
        let parent = *shell.bars.keys().next().expect("bar");
        let _ = shell.update(Message::OpenMenu(parent, Menu::Calendar));
        let popup = shell.menu.as_ref().expect("calendar");
        assert_eq!(popup.parent, parent);
        assert!(matches!(popup.content, Content::Calendar(_)));
        let id = popup.id;
        let _ = shell.update(Message::Opened(id));
        let _ = shell.update(Message::Calendar(id, calendar::Message::Next));
        let _ = shell.view(id);
        let _ = shell.update(Message::ClosePopup(id));
        assert!(shell.menu.is_none());
        assert!(shell.bars.contains_key(&parent));
    }

    #[test]
    fn controls_open_without_a_tray_and_retire_with_the_parent() {
        for request in [Menu::Sound, Menu::Network, Menu::Notifications] {
            let mut shell = with_output();
            let parent = *shell.bars.keys().next().unwrap();
            let output = shell.bars[&parent].output.clone();
            let network = matches!(request, Menu::Network);
            let _ = shell.update(Message::OpenMenu(parent, request));
            let id = shell.menu.as_ref().unwrap().id;
            let _ = shell.update(Message::Associated(id, output));
            assert_eq!(shell.network_menu(), None);
            let _ = shell.update(Message::Opened(id));
            let _ = shell.update(Message::ClosePopup(window::Id::unique()));
            let _ = shell.view(id);
            assert_eq!(shell.network_menu(), network.then_some(id));
            assert_eq!(shell.menu.as_ref().unwrap().id, id);
            assert_eq!(shell.bars.len(), 1);
            let _ = shell.update(Message::Removed(7));
            assert!(shell.menu.is_none());
            assert_eq!(shell.network_menu(), None);
        }
    }

    #[test]
    fn session_menu_works_without_a_tray_and_ignores_stale_replies() {
        let mut shell = with_output();
        let parent = *shell.bars.keys().next().expect("bar");
        let _ = shell.update(Message::OpenMenu(parent, Menu::Session));
        let id = shell.menu.as_ref().expect("session menu").id;
        let _ = shell.update(Message::Opened(id));
        let _ = shell.update(Message::Tray(None, Vec::new()));
        let _ = shell.update(Message::Session(
            window::Id::unique(),
            session::Message::Finished(Ok(())),
        ));
        assert!(matches!(
            shell.menu.as_ref().map(|popup| &popup.content),
            Some(Content::Session(_))
        ));
        let _ = shell.view(id);
        let _ = shell.update(Message::Session(
            id,
            session::Message::Key(keyboard::key::Named::Escape),
        ));
        assert!(shell.menu.is_none());
        assert!(shell.bars.contains_key(&parent));
    }

    #[test]
    fn timed_out_menu_cannot_reappear_as_a_bar() {
        let mut shell = with_output();
        let parent = *shell.bars.keys().next().expect("bar");
        let id = window::Id::unique();
        shell.menu = Some(tray_popup(id, parent));
        let _ = shell.update(Message::OverlayTimeout(id));
        assert!(shell.menu.is_none());
        let _ = shell.update(Message::Opened(id));
        assert!(!shell.bars.contains_key(&id));
        assert!(shell.bars.contains_key(&parent));
    }

    #[test]
    fn overlay_ignores_stale_events_and_closes_with_parent() {
        let mut shell = Shell::new(shell::channel().1);
        let parent = window::Id::unique();
        let previous = window::Id::unique();
        let current = window::Id::unique();
        let _ = shell.update(Message::Opened(parent));
        shell.menu = Some(tray_popup(current, parent));
        shell.cancelled.insert(previous);
        for event in [
            Message::Opened(previous),
            Message::OverlayTimeout(previous),
            Message::Menu(previous, menu::Message::Close),
            Message::Closed(previous),
        ] {
            let _ = shell.update(event);
        }
        assert!(
            shell
                .menu
                .as_ref()
                .is_some_and(|menu| menu.id == current && !menu.opened)
        );
        let _ = shell.update(Message::Opened(current));
        let _ = shell.update(Message::OverlayTimeout(current));
        assert!(shell.menu.as_ref().is_some_and(|menu| menu.opened));
        assert_eq!(shell.menu.as_ref().map(|m| m.id), Some(current));
        assert_eq!(shell.bars.len(), 1);
        let _ = shell.update(Message::Closed(parent));
        assert!(shell.menu.is_none());
    }
}
