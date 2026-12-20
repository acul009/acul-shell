//! Application grid adapted from Baka Launcher (see launcher/LICENSE).
mod calculator;
mod catalog;
mod entry;
mod launch;
mod search;

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{
    button, column, container, grid, image, operation, scrollable, svg, text, text_input,
};
use iced::{Border, Center, Element, Fill, Task, border, color, window};

const SEARCH: &str = "launcher-search";
const GRID: &str = "launcher-results";

const RELOAD_AFTER: Duration = Duration::from_secs(60);
pub type Scan = Result<Arc<Vec<catalog::App>>, String>;

#[derive(Default)]
pub struct State {
    last_reloaded: Option<Instant>,
    query: String,
    calculation: Option<String>,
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
    Copy(String),
    Launch(usize),
    Launched(Result<(), String>),
}

pub fn focus() -> Task<crate::Message> {
    operation::focus(SEARCH)
}

impl State {
    pub fn open(&mut self) -> Task<crate::Message> {
        self.query.clear();
        self.calculation = None;
        self.launching = false;
        self.error = None;
        if self.loading {
            return Task::none();
        }
        if self
            .last_reloaded
            .is_some_and(|last| last.elapsed() < RELOAD_AFTER)
        {
            self.filter();
            return Task::none();
        }
        self.visible.clear();
        self.loading = true;
        Task::perform(
            async {
                tokio::task::spawn_blocking(catalog::scan)
                    .await
                    .map_err(|error| error.to_string())?
                    .map(Arc::new)
                    .map_err(|error| error.to_string())
            },
            crate::Message::CatalogLoaded,
        )
    }

    pub fn update(&mut self, id: window::Id, message: Message) -> Task<crate::Message> {
        match message {
            Message::Query(query) => {
                self.query = query;
                self.calculation = calculator::evaluate(&self.query);
                self.filter();
                if !self.entries.is_empty() {
                    self.error = None;
                }
                operation::snap_to(GRID, scrollable::RelativeOffset::START)
            }
            Message::Submit => {
                if let Some(result) = &self.calculation {
                    return iced::clipboard::write(result.clone())
                        .chain(Task::done(crate::Message::CloseLauncher(id)));
                }
                match self.visible.first() {
                    Some(&index) => self.launch(id, index),
                    None => Task::none(),
                }
            }
            Message::Copy(result) => {
                if self.calculation.as_ref() == Some(&result) {
                    iced::clipboard::write(result).chain(focus())
                } else {
                    Task::none()
                }
            }
            Message::Launch(index) => self.launch(id, index),
            Message::Launched(Ok(())) => Task::done(crate::Message::CloseLauncher(id)),
            Message::Launched(Err(error)) => {
                self.launching = false;
                self.error = Some(error);
                focus()
            }
        }
    }

    pub fn loaded(&mut self, result: Scan) {
        self.loading = false;
        let apps = match result {
            Ok(apps) => Arc::unwrap_or_clone(apps),
            Err(error) => {
                self.error = Some(error);
                self.filter();
                return;
            }
        };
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
        self.last_reloaded = Some(Instant::now());
        self.filter();
    }

    fn filter(&mut self) {
        if self.loading || self.calculation.is_some() {
            self.visible.clear();
        } else {
            self.visible = search::order(&self.entries, &self.query);
        }
    }

    fn launch(&mut self, id: window::Id, index: usize) -> Task<crate::Message> {
        if self.launching || !self.visible.contains(&index) {
            return Task::none();
        }
        let entry = self.entries[index].clone();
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

    pub fn view(&self, id: window::Id) -> Element<'_, crate::Message> {
        let search = text_input("Search applications or calculate", &self.query)
            .id(SEARCH)
            .padding(14)
            .size(17)
            .on_input(Message::Query)
            .on_submit(Message::Submit);
        let mut body = column![search].spacing(16);
        if let Some(result) = &self.calculation {
            body = body.push(
                button(
                    column![
                        text(result)
                            .size(32)
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .color(color!(0xb4befe)),
                        text("Click to copy · Enter to copy and close")
                            .size(14)
                            .color(color!(0xcdd6f4)),
                    ]
                    .spacing(8)
                    .width(Fill),
                )
                .padding(18)
                .width(Fill)
                .style(button::subtle)
                .on_press(Message::Copy(result.clone())),
            );
        } else if let Some(error) = &self.error {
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
        let mut state = State::default();
        let _ = state.open();
        state.loaded(Ok(Arc::new(vec![app("Zulu"), app("Alpha")])));
        state
    }

    #[test]
    fn reopening_reuses_the_catalog_and_resets_search() {
        let mut state = loaded();
        let last = state.last_reloaded;
        let _ = state.update(window::Id::unique(), Message::Query("42".into()));
        assert_eq!(state.open().units(), 0);
        assert_eq!(state.last_reloaded, last);
        assert!(state.query.is_empty() && state.calculation.is_none());
        assert_eq!(state.visible, [1, 0]);
        assert_eq!(state.icons.len(), 2);
    }

    #[test]
    fn repeated_opens_share_a_scan_and_failed_refresh_can_retry() {
        let mut state = State::default();
        assert_eq!(state.open().units(), 1);
        assert_eq!(state.open().units(), 0);
        state.loaded(Ok(Arc::new(vec![app("Alpha")])));
        let expired = std::time::Instant::now() - super::RELOAD_AFTER;
        state.last_reloaded = Some(expired);
        assert_eq!(state.open().units(), 1);
        assert_eq!(state.open().units(), 0);
        state.loaded(Err("scan failed".into()));
        assert_eq!(state.last_reloaded, Some(expired));
        assert_eq!(state.visible, [0]);
        assert_eq!(state.open().units(), 1);
    }

    #[test]
    fn calculation_wins_over_matching_apps_even_when_scan_finishes_later() {
        let id = window::Id::unique();
        let mut state = State::default();
        let _ = state.open();
        let _ = state.update(id, Message::Query("42".into()));
        state.loaded(Ok(Arc::new(vec![app("42")])));
        assert_eq!(state.calculation.as_deref(), Some("42"));
        assert!(state.visible.is_empty());
        assert_eq!(state.update(id, Message::Launch(0)).units(), 0);
        assert!(!state.launching);
        let _ = state.view(id);
    }

    #[test]
    fn copy_click_and_enter_request_clipboard_and_follow_up_without_launching() {
        let id = window::Id::unique();
        let mut state = loaded();
        let _ = state.update(id, Message::Query("2 + 3 * 4".into()));
        assert_eq!(state.calculation.as_deref(), Some("14"));
        assert_eq!(state.update(id, Message::Copy("14".into())).units(), 2);
        assert_eq!(state.update(id, Message::Submit).units(), 2);
        assert_eq!(state.query, "2 + 3 * 4");
        assert!(!state.launching);
    }

    #[test]
    fn invalid_expression_restores_search_and_rejects_stale_copy() {
        let id = window::Id::unique();
        let mut state = loaded();
        let _ = state.update(id, Message::Query("1k + 25".into()));
        assert_eq!(state.calculation.as_deref(), Some("1025"));
        let _ = state.update(id, Message::Query("2 +".into()));
        assert!(state.calculation.is_none());
        assert_eq!(state.update(id, Message::Submit).units(), 0);
        let _ = state.update(id, Message::Query("alpha".into()));
        assert_eq!(state.visible, [1]);
        assert_eq!(state.update(id, Message::Copy("1025".into())).units(), 0);
    }

    #[test]
    fn search_before_scan_finishes_respects_query_and_renders_long_labels() {
        let id = window::Id::unique();
        let mut state = State::default();
        let _ = state.open();
        let _ = state.update(id, Message::Query("alpha".into()));
        state.loaded(Ok(Arc::new(vec![app("Zulu"), app(&"Alpha".repeat(60))])));
        assert_eq!(state.visible, [1]);
        assert!(!state.loading);
        let _ = state.view(id);
    }

    #[test]
    fn stale_click_and_empty_submit_do_nothing() {
        let id = window::Id::unique();
        let mut state = loaded();
        let _ = state.update(id, Message::Query("alpha".into()));
        let _ = state.update(id, Message::Launch(0));
        let _ = state.update(id, Message::Launch(usize::MAX));
        assert!(!state.launching);
        let _ = state.update(id, Message::Query("missing".into()));
        let _ = state.update(id, Message::Submit);
        assert!(!state.launching);
        assert!(state.visible.is_empty());
    }

    #[test]
    fn submit_once_then_retry_after_failure() {
        let id = window::Id::unique();
        let mut state = loaded();
        assert_eq!(state.visible, [1, 0]);
        let _ = state.update(id, Message::Submit);
        assert!(state.launching);
        assert_eq!(state.update(id, Message::Submit).units(), 0);
        assert_eq!(state.update(id, Message::Launch(0)).units(), 0);
        let _ = state.update(id, Message::Launched(Err("Application unavailable".into())));
        assert!(!state.launching);
        assert_eq!(state.error.as_deref(), Some("Application unavailable"));
        let _ = state.update(id, Message::Launch(0));
        assert!(state.error.is_none());
        assert!(state.launching);
    }
}
