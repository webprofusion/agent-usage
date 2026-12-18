#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod brand;
mod instance;
mod providers;
mod tray;
mod ui;
mod updates;
mod usage;

use gpui::{
    App, AppContext, Bounds, Entity, QuitMode, Task, TitlebarOptions, WindowAppearance,
    WindowBounds, WindowHandle, WindowOptions, px, size,
};
use std::time::Duration;
use ui::Dashboard;
use usage::{Provider, Reading};

enum Event {
    Show,
    Refresh,
    Quit,
    Tick,
    TrayUpdates,
    CheckUpdates,
    UpdatesChecked(updates::Status),
    ClaudeConnected(bool),
    Result(Provider, Option<Reading>),
}

fn show(
    view: Entity<Dashboard>,
    cx: &mut App,
) -> Option<Task<gpui::Result<WindowHandle<Dashboard>>>> {
    cx.activate(true);
    if let Some(handle) = cx.windows().first() {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return None;
    }
    let bounds = Bounds::centered(None, size(px(920.), px(738.)), cx);
    Some(cx.open_window(
        WindowOptions {
            app_id: Some("agent-usage".into()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(754.), px(430.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Agent Usage".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |_window, _| {
            #[cfg(windows)]
            reveal_hidden_window(_window);
            view
        },
    ))
}

#[cfg(windows)]
fn reveal_hidden_window(window: &mut gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_SHOW, ShowWindow};

    // A launcher can set SW_HIDE for the process's first window, even if the
    // user requested that window much later by reopening the tray app.
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win) = handle.as_raw()
    {
        let hwnd = win.hwnd.get() as *mut _;
        // SAFETY: this is the live GPUI window on its owning UI thread.
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                ShowWindow(hwnd, SW_SHOW);
                window.activate_window();
            }
        }
    }
}

fn main() -> std::io::Result<()> {
    let background = std::env::args().any(|a| a == "--tray");
    let (tx, rx) = async_channel::unbounded();
    if !instance::start(background, tx.clone())? {
        return Ok(());
    }
    let app = gpui_platform::application().with_quit_mode(QuitMode::Explicit);
    #[cfg(target_os = "macos")]
    {
        // Finder can reopen the bundle without starting another process.
        let reopen = tx.clone();
        app.on_reopen(move |_| {
            let _ = reopen.try_send(Event::Show);
        });
    }
    app.run(move |cx| {
        let mut tray = tray::install(tx.clone());
        if tray.is_none() {
            cx.set_quit_mode(QuitMode::LastWindowClosed)
        }
        #[cfg(target_os = "macos")]
        if tray.is_some() {
            cx.set_activation_policy(gpui::ActivationPolicy::Accessory)
        }
        cx.set_window_appearance(Some(WindowAppearance::Dark));
        let view = cx.new(|_| Dashboard::new(tx.clone(), tray.is_some()));
        if !background || tray.is_none() {
            let _ = tx.try_send(Event::Show);
        }
        let _ = tx.try_send(Event::Refresh);
        let updater = tx.clone();
        cx.spawn(async move |cx| {
            while updater.send(Event::CheckUpdates).await.is_ok() {
                cx.background_executor()
                    .timer(Duration::from_hours(24))
                    .await;
            }
        })
        .detach();
        let timer = tx.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                if timer.send(Event::Tick).await.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(event) = rx.recv().await {
                let mut opening = None;
                cx.update(|cx| {
                    match event {
                        Event::TrayUpdates => {
                            if let Some(url) = view.read(cx).update_status.release_url() {
                                cx.open_url(&url);
                            } else {
                                let _ = tx.try_send(Event::Show);
                                let _ = tx.try_send(Event::CheckUpdates);
                            }
                        }
                        Event::CheckUpdates => {
                            if view.read(cx).update_status != updates::Status::Checking {
                                view.update(cx, |ui, cx| {
                                    ui.update_status = updates::Status::Checking;
                                    cx.notify();
                                });
                                let sender = tx.clone();
                                std::thread::spawn(move || {
                                    let _ =
                                        sender.try_send(Event::UpdatesChecked(updates::check()));
                                });
                            }
                        }
                        Event::UpdatesChecked(status) => view.update(cx, |ui, cx| {
                            ui.update_status = status;
                            cx.notify();
                        }),
                        Event::Show => {
                            opening = show(view.clone(), cx);
                            let _ = tx.try_send(Event::Tick);
                        }
                        Event::ClaudeConnected(success) => view.update(cx, |ui, cx| {
                            ui.end_login(success);
                            let _ = tx.try_send(Event::Tick);
                            cx.notify();
                        }),
                        Event::Quit => cx.quit(),
                        Event::Refresh | Event::Tick => {
                            view.update(cx, |ui, cx| {
                                for provider in
                                    ui.refresh(matches!(event, Event::Refresh), chrono::Utc::now())
                                {
                                    let tx = tx.clone();
                                    std::thread::spawn(move || {
                                        let data = providers::fetch(provider);
                                        let _ = tx.try_send(Event::Result(provider, data));
                                    });
                                }
                                cx.notify();
                            });
                        }
                        Event::Result(provider, data) => view.update(cx, |ui, cx| {
                            ui.received(provider, data);
                            cx.notify();
                        }),
                    }
                    if let Some(tray) = &mut tray {
                        let ui = view.read(cx);
                        tray.update(ui.tooltip(), ui.tray_lines(), &ui.update_status);
                    }
                });
                // Let GPUI register the window before handling another Show.
                if let Some(task) = opening
                    && let Err(err) = task.await
                {
                    eprintln!("Could not open Agent Usage: {err}");
                }
            }
        })
        .detach();
    });
    Ok(())
}
