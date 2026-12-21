//! Notification history grouped by application, newest groups first.
use std::collections::HashMap;

use chrono::Datelike;
use iced::widget::{
    button, column, container, image, row, scrollable, space, stack, text, toggler,
};
use iced::{Center, ContentFit, Element, Fill, border};

use super::{Command, Item, Snapshot};
use crate::{calendar, config, palette, stars};

/// The service already supplies newest-first records. Keep that order within
/// each group and let the first occurrence place the group.
fn groups(snapshot: &Snapshot) -> Vec<(&str, Vec<&Item>)> {
    let mut positions = HashMap::new();
    let mut ordered: Vec<(&str, Vec<&Item>)> = Vec::new();
    for item in &snapshot.items {
        let app = item.app.trim();
        let name = if app.is_empty() {
            "Unknown application"
        } else {
            app
        };
        let index = *positions.entry(name).or_insert_with(|| {
            ordered.push((name, Vec::new()));
            ordered.len() - 1
        });
        ordered[index].1.push(item);
    }
    ordered
}

fn card(item: &Item, available: bool) -> Element<'_, Command> {
    let day = calendar::WEEKDAYS[item.timestamp.weekday().num_days_from_monday() as usize];
    let when = format!("{day} {}", item.timestamp.format("%d.%m.%Y · %H:%M"));
    let mut heading = row![].spacing(8).align_y(Center);
    if let Some(icon) = &item.icon {
        heading = heading.push(
            image(icon.clone())
                .width(30)
                .height(30)
                .content_fit(ContentFit::Contain),
        );
    }
    let mut details = column![text(when).color(palette::MUTED).size(12)]
        .spacing(3)
        .width(Fill);
    if !item.title.is_empty() {
        details = details.push(
            text(&item.title)
                .size(16)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    heading = heading.push(details).push(
        button(text("×").size(19).center())
            .width(28)
            .height(28)
            .padding(0)
            .style(button::subtle)
            .on_press_maybe(available.then_some(Command::Dismiss(item.key))),
    );
    let mut body = column![heading].spacing(8);
    if !item.body.is_empty() {
        body = body.push(
            text(&item.body)
                .size(14)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    if available && item.active && !item.actions.is_empty() {
        let actions = row(item.actions.iter().map(|(key, label)| {
            let caption = if label.trim().is_empty() {
                "Open"
            } else {
                label.as_str()
            };
            button(text(caption).size(14).wrapping(text::Wrapping::WordOrGlyph))
                .style(button::subtle)
                .padding([6, 10])
                .on_press(Command::Invoke(item.key, key.clone()))
                .into()
        }))
        .spacing(6)
        .wrap();
        body = body.push(actions);
    }
    container(body)
        .padding(12)
        .width(Fill)
        .style(move |theme: &iced::Theme| {
            let edge = if item.critical {
                palette::ERROR
            } else if item.unread {
                theme.palette().primary
            } else {
                palette::EDGE
            };
            container::background(palette::HOVER).border(border::rounded(10).width(1).color(edge))
        })
        .into()
}

pub fn view(snapshot: &Snapshot, settings: config::Stars) -> Element<'_, Command> {
    let available = snapshot.available;
    let mut header = row![text("Notifications").size(21), space().width(Fill)].align_y(Center);
    if !snapshot.items.is_empty() && available {
        header = header.push(
            button(text("Clear all").size(14))
                .style(button::subtle)
                .on_press(Command::Clear(
                    snapshot.items.iter().map(|item| item.key).collect(),
                )),
        );
    }
    let mut content = column![header].spacing(14);
    if available {
        content = content.push(
            row![
                text("Do not disturb").size(15),
                space().width(Fill),
                toggler(snapshot.dnd).on_toggle(Command::Dnd)
            ]
            .align_y(Center),
        );
    } else {
        content = content.push(
            text("Notification service unavailable")
                .size(14)
                .color(palette::MUTED),
        );
    }
    if snapshot.items.is_empty() {
        let caption = if available {
            "All caught up"
        } else {
            "No notifications"
        };
        content = content.push(
            stack![
                container(text(caption).size(15).color(palette::MUTED))
                    .center_x(Fill)
                    .center_y(112)
            ]
            .push_under(stars::view(settings)),
        );
    } else {
        let mut history = column![].spacing(14);
        for (app, items) in groups(snapshot) {
            let mut group = column![
                text(app)
                    .size(14)
                    .color(palette::MUTED)
                    .wrapping(text::Wrapping::WordOrGlyph)
            ]
            .spacing(6);
            for item in items {
                group = group.push(card(item, available));
            }
            history = history.push(group);
        }
        content = content.push(
            container(scrollable(history.padding(iced::Padding::ZERO.right(12)))).max_height(460),
        );
    }
    container(content)
        .width(380)
        .padding(14)
        .clip(true)
        .style(|_| {
            container::background(palette::PANEL.scale_alpha(0.92)).border(border::rounded(14))
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::Key;
    use std::sync::Arc;

    #[test]
    fn history_preserves_application_and_message_recency() {
        let mut snapshot = Snapshot::default();
        let _ = view(&snapshot, config::Stars::default());
        for (id, app) in [(3, "Mail"), (2, "Chat"), (1, "Mail")] {
            snapshot.items.push(Arc::new(Item {
                key: Key {
                    generation: 1,
                    id,
                    revision: u64::from(id),
                },
                app: app.into(),
                title: String::new(),
                body: "Body".into(),
                icon: None,
                actions: vec![("default".into(), String::new())],
                timestamp: chrono::Local::now(),
                unread: true,
                active: id != 1,
                popup: false,
                critical: false,
            }));
        }
        snapshot.available = true;
        let ordered = groups(&snapshot);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].0, "Mail");
        assert_eq!(ordered[0].1[1].key.id, 1);
        assert_eq!(ordered[1].0, "Chat");
        let _ = view(&snapshot, config::Stars::default());
    }
}
