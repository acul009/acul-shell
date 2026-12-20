//! Application grid adapted from Baka Launcher (see launcher/LICENSE).
mod catalog;
mod entry;
mod launch;
mod search;

use std::sync::Arc;

use iced::widget::{
    button, column, container, grid, image, operation, scrollable, svg, text, text_input,
};
use iced::{Border, Center, Element, Fill, Task, border, color, window};

const SEARCH: &str = "launcher-search";
const GRID: &str = "launcher-results";

pub struct State {
    id: window::Id,
    query: String,
    entries: Vec<entry::Entry>,
    icons: Vec<Icon>,
    visible: Vec<usize>,
    loading: bool,
    launching: bool,
    error: Option<String>,
}

enum Icon {
    Svg(svg::Handle),
    Raster(image::Handle),
}

#[derive(Debug, Clone)]
pub enum Message {
    Query(String),
    Submit,
    Launch(usize),
    Loaded(Result<Arc<Vec<catalog::App>>, String>),
    Launched(Result<(), String>),
}

pub fn focus() -> Task<crate::Message> {
    operation::focus(SEARCH)
}

impl State {
    pub fn new(id: window::Id) -> (Self, Task<crate::Message>) {
        let state = Self {
            id,
            query: String::new(),
            entries: Vec::new(),
            icons: Vec::new(),
            visible: Vec::new(),
            loading: true,
            launching: false,
            error: None,
        };
        let scan = Task::perform(
            async {
                tokio::task::spawn_blocking(catalog::scan)
                    .await
                    .map_err(|error| error.to_string())?
                    .map(Arc::new)
                    .map_err(|error| error.to_string())
            },
            move |apps| crate::Message::Launcher(id, Message::Loaded(apps)),
        );
        (state, scan)
    }

    pub fn update(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::Query(query) => {
                self.query = query;
                self.visible = search::order(&self.entries, &self.query);
                if !self.entries.is_empty() {
                    self.error = None;
                }
                operation::snap_to(GRID, scrollable::RelativeOffset::START)
            }
            Message::Loaded(result) => {
                self.loading = false;
                match result {
                    Ok(apps) => self.load(Arc::unwrap_or_clone(apps)),
                    Err(error) => self.error = Some(error),
                }
                Task::none()
            }
            Message::Submit => match self.visible.first() {
                Some(&index) => self.launch(index),
                None => Task::none(),
            },
            Message::Launch(index) => self.launch(index),
            Message::Launched(Ok(())) => Task::done(crate::Message::CloseLauncher(self.id)),
            Message::Launched(Err(error)) => {
                self.launching = false;
                self.error = Some(error);
                focus()
            }
        }
    }

    fn load(&mut self, apps: Vec<catalog::App>) {
        let fallback =
            svg::Handle::from_memory(include_bytes!("launcher/application.svg").as_slice());
        (self.entries, self.icons) = apps
            .into_iter()
            .map(|app| {
                let icon = match app.icon {
                    Some(catalog::Icon::Svg(bytes)) => Icon::Svg(svg::Handle::from_memory(bytes)),
                    Some(catalog::Icon::Raster(bytes)) => {
                        Icon::Raster(image::Handle::from_bytes(bytes))
                    }
                    None => Icon::Svg(fallback.clone()),
                };
                (app.entry, icon)
            })
            .unzip();
        self.visible = search::order(&self.entries, &self.query);
    }

    fn launch(&mut self, index: usize) -> Task<crate::Message> {
        if self.launching || !self.visible.contains(&index) {
            return Task::none();
        }
        let entry = self.entries[index].clone();
        let id = self.id;
        self.launching = true;
        self.error = None;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || launch::spawn(&entry))
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())
            },
            move |result| crate::Message::Launcher(id, Message::Launched(result)),
        )
    }

    fn tile(&self, index: usize) -> Element<'_, Message> {
        let icon: Element<'_, Message> = match &self.icons[index] {
            Icon::Svg(handle) => svg(handle.clone()).width(42).height(42).into(),
            Icon::Raster(handle) => image(handle.clone()).width(42).height(42).into(),
        };
        let first = self.visible.first() == Some(&index);
        let label = text(&self.entries[index].name)
            .size(14)
            .wrapping(text::Wrapping::WordOrGlyph)
            .width(Fill)
            .height(54)
            .align_x(Center);
        button(column![icon, label].align_x(Center).spacing(8))
            .style(move |_, status| button::Style {
                background: Some(
                    match status {
                        button::Status::Hovered | button::Status::Pressed => color!(0x313244),
                        _ if first => color!(0x26263b),
                        _ => color!(0x191926),
                    }
                    .into(),
                ),
                text_color: color!(0xcdd6f4),
                border: Border {
                    color: if first {
                        color!(0xb4befe)
                    } else {
                        color!(0x313244)
                    },
                    width: 1.,
                    radius: 9.into(),
                },
                ..Default::default()
            })
            .width(Fill)
            .height(126)
            .padding(10)
            .clip(true)
            .on_press_maybe((!self.launching).then_some(Message::Launch(index)))
            .into()
    }

    pub fn view(&self) -> Element<'_, crate::Message> {
        let search = text_input("Search applications", &self.query)
            .id(SEARCH)
            .padding(14)
            .size(17)
            .on_input(Message::Query)
            .on_submit(Message::Submit);
        let mut body = column![search].spacing(16);
        if let Some(error) = &self.error {
            body = body.push(text(error).size(14).color(color!(0xf38ba8)));
        } else if self.loading {
            body = body.push(text("Loading applications…"));
        } else if self.visible.is_empty() {
            body = body.push(text(if self.entries.is_empty() {
                "No applications found"
            } else {
                "No matching applications"
            }));
        }
        if !self.visible.is_empty() {
            let apps = grid(self.visible.iter().map(|&index| self.tile(index)))
                .fluid(150)
                .height(iced::Shrink)
                .spacing(8);
            body = body.push(scrollable(apps).spacing(8).height(Fill).id(GRID));
        }
        let id = self.id;
        let panel: Element<'_, Message> = container(body)
            .width(Fill)
            .height(Fill)
            .padding(22)
            .max_width(1000)
            .max_height(650)
            .style(|_| container::background(color!(0x10111b)).border(border::rounded(18)))
            .into();
        panel.map(move |message| crate::Message::Launcher(id, message))
    }
}

#[cfg(test)]
mod tests {
    use super::{Message, State, catalog, entry};
    use iced::window;
    use std::sync::Arc;

    fn app(name: &str) -> catalog::App {
        let entry = entry::Entry::parse(
            format!("{name}.desktop"),
            "/tmp/example.desktop".into(),
            &format!("[Desktop Entry]\nType=Application\nName={name}\nExec=example\n"),
            "C",
        )
        .expect("valid entry")
        .expect("application");
        catalog::App { entry, icon: None }
    }

    fn loaded() -> State {
        let (mut state, _) = State::new(window::Id::unique());
        let _ = state.update(Message::Loaded(Ok(Arc::new(vec![
            app("Zulu"),
            app("Alpha"),
        ]))));
        state
    }

    #[test]
    fn search_before_scan_finishes_respects_query_and_renders_long_labels() {
        let (mut state, _) = State::new(window::Id::unique());
        let _ = state.update(Message::Query("alpha".into()));
        let _ = state.update(Message::Loaded(Ok(Arc::new(vec![
            app("Zulu"),
            app(&"Alpha".repeat(60)),
        ]))));
        assert_eq!(state.visible, [1]);
        assert!(!state.loading);
        let _ = state.view();
    }

    #[test]
    fn stale_click_and_empty_submit_do_nothing() {
        let mut state = loaded();
        let _ = state.update(Message::Query("alpha".into()));
        let _ = state.update(Message::Launch(0));
        let _ = state.update(Message::Launch(usize::MAX));
        assert!(!state.launching);
        let _ = state.update(Message::Query("missing".into()));
        let _ = state.update(Message::Submit);
        assert!(!state.launching);
        assert!(state.visible.is_empty());
    }

    #[test]
    fn submit_once_then_retry_after_failure() {
        let mut state = loaded();
        assert_eq!(state.visible, [1, 0]);
        let _ = state.update(Message::Submit);
        assert!(state.launching);
        assert_eq!(state.update(Message::Submit).units(), 0);
        assert_eq!(state.update(Message::Launch(0)).units(), 0);
        let _ = state.update(Message::Launched(Err("Application unavailable".into())));
        assert!(!state.launching);
        assert_eq!(state.error.as_deref(), Some("Application unavailable"));
        let _ = state.update(Message::Launch(0));
        assert!(state.error.is_none());
        assert!(state.launching);
    }
}
