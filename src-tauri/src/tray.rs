//! The tray icon and its menu: open FClient, start FiveM, join one of your servers (pinned first, then the ones
//! played last), quit. The join list is rebuilt only when it changes.

use crate::state::Shared;
use crate::{commands, engine};
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};
use uuid::Uuid;

const ID: &str = "main";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let servers = app.state::<Shared>().lock().quick_join();
    let menu = menu(app, &servers)?;
    app.state::<Shared>().lock().tray_servers = servers;
    let mut tray = TrayIconBuilder::with_id(ID)
        .tooltip("FClient")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                commands::show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Rebuilds the menu when the servers it would show changed (renamed, pinned, played, signed out).
pub fn refresh(app: &AppHandle) {
    let servers = {
        let shared = app.state::<Shared>();
        let mut inner = shared.lock();
        let servers = inner.quick_join();
        if servers == inner.tray_servers {
            return;
        }
        inner.tray_servers = servers.clone();
        servers
    };
    let (Some(tray), Ok(menu)) = (app.tray_by_id(ID), menu(app, &servers)) else { return };
    let _ = tray.set_menu(Some(menu));
}

fn menu<R: Runtime>(app: &AppHandle<R>, servers: &[(Uuid, String)]) -> tauri::Result<Menu<R>> {
    let both = {
        let shared = app.state::<Shared>();
        let inner = shared.lock();
        inner.installs.legacy.is_some() && inner.installs.enhanced.is_some()
    };
    let open = MenuItem::with_id(app, "open", "Open FClient", true, None::<&str>)?;
    let launch = MenuItem::with_id(app, "launch", "Start FiveM", true, None::<&str>)?;
    let launch_enhanced = MenuItem::with_id(app, "launch-enhanced", "Start FiveM Enhanced", true, None::<&str>)?;
    let joins: Vec<MenuItem<R>> = servers
        .iter()
        .map(|(id, name)| MenuItem::with_id(app, format!("join:{id}"), short(name), true, None::<&str>))
        .collect::<tauri::Result<_>>()?;
    let join_items: Vec<&dyn IsMenuItem<R>> = joins.iter().map(|i| i as &dyn IsMenuItem<R>).collect();
    let join = Submenu::with_items(app, "Join a server", !joins.is_empty(), &join_items)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit FClient", true, None::<&str>)?;

    let mut items: Vec<&dyn IsMenuItem<R>> = vec![&open, &launch];
    if both {
        items.push(&launch_enhanced);
    }
    items.extend([&separator as &dyn IsMenuItem<R>, &join, &separator2, &quit]);
    Menu::with_items(app, &items)
}

/// Menus get no ellipsis of their own.
fn short(name: &str) -> String {
    let name = name.trim();
    if name.chars().count() <= 40 {
        return name.to_string();
    }
    format!("{}…", name.chars().take(39).collect::<String>().trim_end())
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => commands::show_window(app),
        "launch" => {
            let _ = commands::launch_fivem(app.state::<Shared>(), None);
        }
        "launch-enhanced" => {
            let _ = commands::launch_fivem(app.state::<Shared>(), Some(fclient_core::fivem::Edition::Enhanced));
        }
        "quit" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { engine::quit(&app).await });
        }
        other => {
            let Some(server_id) = other.strip_prefix("join:").and_then(|id| Uuid::parse_str(id).ok()) else { return };
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(message) = commands::join_server(&app, server_id, true).await {
                    use tauri_plugin_notification::NotificationExt;
                    let _ = app.notification().builder().title("Couldn't join").body(message).show();
                }
            });
        }
    }
}
