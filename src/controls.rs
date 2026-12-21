//! Compact status controls between the scrollable tray and power button.
use crate::{Menu, Message, bar, notifications, palette};
use iced::widget::{button, container, row, space, stack, svg};
use iced::{Element, Fill, border, window};

const COUNT: i32 = 3;
const GAP: i32 = 4;
pub const WIDTH: i32 = COUNT * bar::CONTENT_SIZE + (COUNT - 1) * GAP + 8;

fn control(
    id: window::Id,
    menu: Menu,
    icon: svg::Handle,
    marked: bool,
) -> Element<'static, Message> {
    let image = svg(icon)
        .width(bar::ICON_SIZE as f32)
        .height(bar::ICON_SIZE as f32);
    let mut content = stack![container(image).center(Fill)];
    if marked {
        content = content.push(
            container(
                container(space())
                    .width(7)
                    .height(7)
                    .style(|theme: &iced::Theme| {
                        container::background(theme.palette().primary).border(border::rounded(4))
                    }),
            )
            .align_right(Fill),
        );
    }
    button(content)
        .width(bar::CONTENT_SIZE as f32)
        .height(bar::CONTENT_SIZE as f32)
        .padding(0)
        .style(|_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then_some(palette::HOVER.into()),
            border: border::rounded(6),
            ..Default::default()
        })
        .on_press(Message::OpenMenu(id, menu))
        .into()
}

pub fn view(
    id: window::Id,
    notices: &notifications::Snapshot,
    sound: &crate::sound::State,
    connected: bool,
) -> Element<'static, Message> {
    let bell = if notices.dnd {
        include_bytes!("controls/quiet.svg").as_slice()
    } else {
        include_bytes!("controls/bell.svg").as_slice()
    };
    let bell = control(
        id,
        Menu::Notifications,
        svg::Handle::from_memory(bell),
        notices.items.iter().any(|item| item.unread),
    );
    let speaker = iced::widget::mouse_area(control(id, Menu::Sound, sound.icon(), false))
        .on_middle_press(Message::Sound(crate::sound::Message::TOGGLE_MUTE))
        .on_scroll(|delta| Message::Sound(crate::sound::Message::wheel(delta)));
    let cable = if connected {
        include_bytes!("controls/ethernet.svg").as_slice()
    } else {
        include_bytes!("controls/disconnected.svg").as_slice()
    };
    let ethernet = control(id, Menu::Network, svg::Handle::from_memory(cable), false);
    row![speaker, ethernet, bell].spacing(GAP as f32).into()
}
