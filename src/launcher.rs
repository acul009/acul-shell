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
use iced::{Border, Center, Element, Fill, Task, border, color};

const SEARCH: &str = "launcher-search";
const GRID: &str = "launcher-results";

const RELOAD_AFTER: Duration = Duration::from_secs(60);
/// Scans can complete after the launcher window has been replaced.
pub type Scan = Result<Arc<Vec<catalog::App>>, String>;

/// Cached application tiles and the current search session.
#[derive(Default)]
pub struct State {
    last_reloaded: Option<Instant>,
    query: String,
    calculation: Option<String>,
    tiles: Vec<Tile>,
    visible: Vec<usize>,
    loading: bool,
    launching: bool,
    error: Option<String>,
}

struct Tile {
    entry: entry::Entry,
    icon: Icon,
}

enum Icon {
    Svg(svg::Handle),
    Raster(image::Handle),
}

/// Launcher interactions and asynchronous launch results.
#[derive(Debug, Clone)]
pub enum Message {
    Query(String),
    Submit,
    Close,
    Copy(String),
    Launch(usize),
    Launched(Result<(), String>),
}

/// Focus the search field once Wayland has opened the surface.
pub fn focus<M>() -> Task<M> {
    operation::focus(SEARCH)
}

impl State {
    /// Reset the query and start a scan only when the cache is stale.
    pub fn open(&mut self) -> Task<Scan> {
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
        Task::future(async {
            tokio::task::spawn_blocking(catalog::scan)
                .await
                .map_err(|error| error.to_string())?
                .map(Arc::new)
                .map_err(|error| error.to_string())
        })
    }

    /// Handle input and emit a close request after a successful submission.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Query(query) => {
                self.query = query;
                self.calculation = calculator::evaluate(&self.query);
                self.filter();
                if !self.tiles.is_empty() {
                    self.error = None;
                }
                operation::snap_to(GRID, scrollable::RelativeOffset::START)
            }
            Message::Submit => {
                if let Some(result) = &self.calculation {
                    return iced::clipboard::write(result.clone())
                        .chain(Task::done(Message::Close));
                }
                match self.visible.first() {
                    Some(&index) => self.launch(index),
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
            Message::Launch(index) => self.launch(index),
            Message::Close => Task::none(),
            Message::Launched(Ok(())) => Task::done(Message::Close),
            Message::Launched(Err(error)) => {
                self.launching = false;
                self.error = Some(error);
                focus()
            }
        }
    }

    /// Prepare image handles once and apply the latest query to the new catalog.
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
        self.tiles = apps
            .into_iter()
            .map(|app| {
                let icon = match app.icon {
                    Some(catalog::Icon::Svg(bytes)) => Icon::Svg(svg::Handle::from_memory(bytes)),
                    Some(catalog::Icon::Raster(bytes)) => {
                        Icon::Raster(image::Handle::from_bytes(bytes))
                    }
                    None => Icon::Svg(fallback.clone()),
                };
                Tile {
                    entry: app.entry,
                    icon,
                }
            })
            .collect();
        self.last_reloaded = Some(Instant::now());
        self.filter();
    }

    fn filter(&mut self) {
        if self.loading || self.calculation.is_some() {
            self.visible.clear();
        } else {
            self.visible = search::order(self.tiles.iter().map(|tile| &tile.entry), &self.query);
        }
    }

    fn launch(&mut self, index: usize) -> Task<Message> {
        if self.launching || !self.visible.contains(&index) {
            return Task::none();
        }
        let entry = self.tiles[index].entry.clone();
        self.launching = true;
        self.error = None;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || launch::spawn(&entry))
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())
            },
            Message::Launched,
        )
    }

    fn tile(&self, index: usize) -> Element<'_, Message> {
        let icon: Element<'_, Message> = match &self.tiles[index].icon {
            Icon::Svg(handle) => svg(handle.clone()).width(42).height(42).into(),
            Icon::Raster(handle) => image(handle.clone()).width(42).height(42).into(),
        };
        let first = self.visible.first() == Some(&index);
        let label = text(&self.tiles[index].entry.name)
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

    /// Show the calculation or ordered application grid for the current query.
    pub fn view(&self) -> Element<'_, Message> {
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
            body = body.push(text(if self.tiles.is_empty() {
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
        container(body)
            .width(Fill)
            .height(Fill)
            .padding(22)
            .max_width(1000)
            .max_height(650)
            .style(|_| container::background(color!(0x10111b)).border(border::rounded(18)))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::{Message, State, catalog, entry};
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
        let _ = state.update(Message::Query("42".into()));
        assert_eq!(state.open().units(), 0);
        assert_eq!(state.last_reloaded, last);
        assert!(state.query.is_empty() && state.calculation.is_none());
        assert_eq!(state.visible, [1, 0]);
        assert_eq!(state.tiles.len(), 2);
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
        let mut state = State::default();
        let _ = state.open();
        let _ = state.update(Message::Query("42".into()));
        state.loaded(Ok(Arc::new(vec![app("42")])));
        assert_eq!(state.calculation.as_deref(), Some("42"));
        assert!(state.visible.is_empty());
        assert_eq!(state.update(Message::Launch(0)).units(), 0);
        assert!(!state.launching);
        let _ = state.view();
    }

    #[test]
    fn copy_click_and_enter_request_clipboard_and_follow_up_without_launching() {
        let mut state = loaded();
        let _ = state.update(Message::Query("2 + 3 * 4".into()));
        assert_eq!(state.calculation.as_deref(), Some("14"));
        assert_eq!(state.update(Message::Copy("14".into())).units(), 2);
        assert_eq!(state.update(Message::Submit).units(), 2);
        assert_eq!(state.query, "2 + 3 * 4");
        assert!(!state.launching);
    }

    #[test]
    fn invalid_expression_restores_search_and_rejects_stale_copy() {
        let mut state = loaded();
        let _ = state.update(Message::Query("1k + 25".into()));
        assert_eq!(state.calculation.as_deref(), Some("1025"));
        let _ = state.update(Message::Query("2 +".into()));
        assert!(state.calculation.is_none());
        assert_eq!(state.update(Message::Submit).units(), 0);
        let _ = state.update(Message::Query("alpha".into()));
        assert_eq!(state.visible, [1]);
        assert_eq!(state.update(Message::Copy("1025".into())).units(), 0);
    }

    #[test]
    fn search_before_scan_finishes_respects_query_and_renders_long_labels() {
        let mut state = State::default();
        let _ = state.open();
        let _ = state.update(Message::Query("alpha".into()));
        state.loaded(Ok(Arc::new(vec![app("Zulu"), app(&"Alpha".repeat(60))])));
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
