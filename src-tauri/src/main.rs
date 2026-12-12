#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("LazyAF drives Windows input APIs and only builds for Windows.");

mod config;
mod controller;

use std::sync::mpsc::channel;
use std::sync::Arc;

use lazyaf_engine::win::{self, Capture};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, DeviceEventFilter, Manager, RunEvent, State, WindowEvent};

use config::Config;
use controller::Controller;

type Ctl<'a> = State<'a, Arc<Controller>>;

#[tauri::command]
fn load(ctl: Ctl) -> Config {
    ctl.config()
}

#[tauri::command]
fn save(app: AppHandle, ctl: Ctl, config: Config) -> Result<(), String> {
    ctl.set_config(&app, config)
}

#[tauri::command]
fn start(app: AppHandle, ctl: Ctl) {
    ctl.start(&app, controller::Source::Ui);
}

#[tauri::command]
fn stop(ctl: Ctl) {
    ctl.stop();
}

#[tauri::command]
fn capture(app: AppHandle, ctl: Ctl, kind: String) {
    let kind = match kind.as_str() {
        "key" => Capture::Key,
        "point" => Capture::Point,
        "points" => Capture::Points,
        _ => Capture::None,
    };
    ctl.capture(&app, kind);
}

#[tauri::command]
fn record(app: AppHandle, ctl: Ctl, on: bool) {
    ctl.record(&app, on);
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("show", "Open LazyAF")?,
            &item("toggle", "Start / stop")?,
            &item("quit", "Quit")?,
        ],
    )?;
    let mut builder = TrayIconBuilder::new()
        .tooltip("LazyAF")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "toggle" => app
                .state::<Arc<Controller>>()
                .toggle(app, controller::Source::Ui),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        // Without this, Windows stops calling our keyboard hook while the
        // app's own window has focus.
        .device_event_filter(DeviceEventFilter::Always)
        .setup(|app| {
            let handle = app.handle().clone();
            let path = app.path().app_config_dir()?.join("config.json");
            let ctl = Arc::new(Controller::new(path));
            app.manage(ctl.clone());

            let (tx, rx) = channel();
            win::install_hooks(tx);
            ctl.apply(&handle);
            std::thread::spawn(move || {
                for event in rx {
                    ctl.handle(&handle, event);
                }
            });
            tray(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if app.state::<Arc<Controller>>().config().prefs.close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            load, save, start, stop, capture, record
        ])
        .build(tauri::generate_context!())
        .expect("failed to start LazyAF");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // Let the runner release anything it is holding down.
            app.state::<Arc<Controller>>().shutdown();
        }
    });
}
