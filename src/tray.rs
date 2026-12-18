use crate::Event;
use async_channel::Sender;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

fn icon() -> Icon {
    let pixels = crate::brand::pixels(32, cfg!(target_os = "macos"));
    Icon::from_rgba(pixels, 32, 32).unwrap()
}

pub struct Tray {
    icon: TrayIcon,
    menu: Menu,
    summaries: Vec<MenuItem>,
    updates: MenuItem,
}

impl Tray {
    pub fn update(&mut self, tooltip: String, lines: Vec<String>, status: &crate::updates::Status) {
        let text = match status {
            crate::updates::Status::Available(tag) => format!("Update available · {tag}"),
            _ => "Check for updates".to_owned(),
        };
        if self.updates.text() != text {
            self.updates.set_text(text);
        }
        let _ = self.icon.set_tooltip(Some(tooltip));
        while self.summaries.len() > lines.len() {
            let _ = self.menu.remove(&self.summaries.pop().unwrap());
        }
        for (index, line) in lines.iter().enumerate() {
            if let Some(item) = self.summaries.get(index) {
                if item.text() != *line {
                    item.set_text(line);
                }
            } else {
                let item = MenuItem::new(line, false, None);
                if self.menu.insert(&item, index).is_err() {
                    break;
                }
                self.summaries.push(item);
            }
        }
    }
}

pub fn install(tx: Sender<Event>) -> Option<Tray> {
    let menu = Menu::new();
    let show = MenuItem::new("Show Agent Usage", true, None);
    let refresh = MenuItem::new("Refresh usage", true, None);
    let updates = MenuItem::new("Check for updates", true, None);
    let quit = MenuItem::new("Quit Agent Usage", true, None);
    menu.append_items(&[
        &PredefinedMenuItem::separator(),
        &show,
        &refresh,
        &updates,
        &PredefinedMenuItem::separator(),
        &quit,
    ])
    .ok()?;
    let ids = (
        show.id().clone(),
        refresh.id().clone(),
        quit.id().clone(),
        updates.id().clone(),
    );
    let sender = tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let action = if event.id == ids.0 {
            Event::Show
        } else if event.id == ids.1 {
            Event::Refresh
        } else if event.id == ids.2 {
            Event::Quit
        } else if event.id == ids.3 {
            Event::TrayUpdates
        } else {
            return;
        };
        let _ = sender.try_send(action);
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = tx.try_send(Event::Show);
        }
    }));
    let builder = TrayIconBuilder::new();
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon());
    let icon = builder
        .with_menu(Box::new(menu.clone()))
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(true)
        .with_tooltip("Agent Usage")
        .build()
        .ok()?;
    Some(Tray {
        icon,
        menu,
        summaries: Vec::new(),
        updates,
    })
}
