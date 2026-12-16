//! The FClient desktop app: a Tauri shell around fclient-core.
//!
//! Closing the window destroys it (WebView2 and all), so FClient in the tray is only the Rust core: a few MB, one
//! process-list look every 5 s, and a request only when something changed.

mod cmd_browse;
mod cmd_mods;
mod cmd_profiles;
mod cmd_tools;
mod commands;
mod discord;
mod engine;
mod overlay;
mod secrets;
mod state;
mod tray;

use state::Shared;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

/// `--join <address>` and `--join-last` (shortcuts) and `--background` (start with Windows).
fn handle_args(app: &AppHandle, args: &[String]) {
    if args.iter().any(|a| a == fclient_core::shortcuts::JOIN_LAST) {
        // The server played last; with none (nothing played yet, or signed out) the window opens instead.
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let id = app.state::<Shared>().lock().last_played_server();
            match id {
                Some(id) => {
                    let _ = commands::join_server(&app, id, false).await;
                }
                None => commands::show_window(&app),
            }
        });
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--join") {
        // Only a real server address is saved and joined. Anything on this PC can start FClient with arguments,
        // so this never closes a running FiveM (the in-app Join button can).
        if let Some(address) = args.get(i + 1).and_then(|a| fclient_core::address::normalize(a)).map(|n| n.address) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let shared = app.state::<Shared>();
                let id = shared.lock().server_for_address(&address, false, None, None);
                if let Some(id) = id {
                    let _ = commands::join_server(&app, id, false).await;
                }
            });
        }
    }
}

/// "Start FClient with Windows" shows what Windows will really do: the installer's checkbox and Task Manager's startup
/// list change the same entry as the setting.
fn sync_start_with_windows(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    let Ok(on) = app.autolaunch().is_enabled() else { return };
    let shared = app.state::<Shared>();
    let mut inner = shared.lock();
    if inner.local.start_with_windows != on {
        inner.local.start_with_windows = on;
        inner.save_local();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            handle_args(app, &args);
            if !args.iter().any(|a| a == "--join" || a == fclient_core::shortcuts::JOIN_LAST) {
                commands::show_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--background"])))
        // The overlay's shortcut: a Windows hotkey (RegisterHotKey), not a keyboard hook.
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        overlay::shortcut_pressed(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            app.manage(Shared::new(fclient_core::store::data_dir()));
            sync_start_with_windows(app.handle());
            overlay::apply(app.handle());
            overlay::start(app.handle().clone());
            engine::restore(app.handle());
            tray::create(app.handle())?;
            engine::start(app.handle().clone());
            let args: Vec<String> = std::env::args().collect();
            if !args.iter().any(|a| a == "--background") {
                commands::show_window(app.handle());
            }
            handle_args(app.handle(), &args);
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match (window.label(), event) {
                ("main", WindowEvent::Destroyed) => {
                    let close_to_tray = {
                        let shared = app.state::<Shared>();
                        let mut inner = shared.lock();
                        inner.window_visible = false;
                        inner.local.close_to_tray
                    };
                    // Quit now when that's the setting, also while the overlay's windows are still open.
                    if !close_to_tray {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move { engine::quit(&app).await });
                    }
                }
                (overlay::PANEL, WindowEvent::Focused(false)) => overlay::panel_blurred(app),
                (label, WindowEvent::Destroyed) => overlay::destroyed(app, label),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_window_visible,
            commands::login,
            commands::register,
            commands::login_discord,
            commands::logout,
            commands::use_offline,
            commands::leave_offline,
            commands::dismiss_notice,
            commands::launch_fivem,
            commands::join,
            commands::server_status,
            commands::add_server,
            commands::update_server,
            commands::create_shortcut,
            commands::set_server_edition,
            commands::set_settings,
            commands::search_folders,
            commands::set_server_profile,
            commands::queue_watch,
            commands::queue_unwatch,
            commands::cancel_reconnect,
            commands::friend_request,
            commands::accept_request,
            commands::dismiss_request,
            commands::remove_friend,
            commands::packs_state,
            commands::pack_import,
            commands::pack_apply,
            commands::pack_restore,
            commands::pack_remove,
            commands::pack_export,
            commands::pack_capture,
            commands::set_mods_enabled,
            commands::set_server_pack,
            commands::pack_preview,
            commands::quit,
            commands::overlay_view,
            commands::overlay_fit,
            commands::overlay_close_panel,
            commands::overlay_open_app,
            commands::overlay_move_widget,
            commands::overlay_move_done,
            commands::overlay_reset_positions,
            commands::overlay_test_toast,
            commands::overlay_dismiss_toast,
            cmd_browse::browse_servers,
            cmd_tools::tools_cache,
            cmd_tools::tools_clean,
            cmd_tools::tools_crashes,
            cmd_tools::tools_disk,
            cmd_tools::open_folder,
            cmd_profiles::profiles_state,
            cmd_profiles::profile_save,
            cmd_profiles::profile_apply,
            cmd_profiles::profile_delete,
            cmd_profiles::profile_export,
            cmd_profiles::profile_import,
            cmd_profiles::graphics_preset,
            cmd_profiles::set_update_channel,
            cmd_mods::mods_state,
            cmd_mods::mod_set_enabled,
            cmd_mods::mod_remove,
            cmd_mods::mod_install,
            cmd_mods::nve_set_enabled,
            cmd_mods::reshade_install,
            cmd_mods::reshade_set_enabled,
            cmd_mods::reshade_connect,
            cmd_mods::reshade_remove,
        ])
        .build(tauri::generate_context!())
        .expect("FClient could not start");

    app.run(|app, event| {
        // The last window closed: stay in the tray, or quit (with a last sync) when the user turned that off.
        if let RunEvent::ExitRequested { api, code: None, .. } = event {
            api.prevent_exit();
            let close_to_tray = app.state::<Shared>().lock().local.close_to_tray;
            if !close_to_tray {
                let app = app.clone();
                tauri::async_runtime::spawn(async move { engine::quit(&app).await });
            }
        }
    });
}
