//! bbar: opens apps, files and commands from the keyboard.
//!
//! Blood decides what to show (`core/`), blood-tree finds the files, and this crate draws the window with Rune.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod desktop;
mod files;
mod icons;
mod others;
mod preview;
mod processes;
mod scripts;
mod state;
mod theme;
mod typist;
mod vault;
mod view;

use std::path::PathBuf;

use rune::login_item::LoginItemOptions;
use rune::raw_window_handle::RawWindowHandle;
use rune::{App, AppHandle, AppSpec, CpuFirst, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, WindowOptions};

use state::State;

/// Starts without showing the window.
const BACKGROUND: &str = "--background";
const ID: &str = "dev.aquitano.bbar";

pub fn login() -> LoginItemOptions {
    LoginItemOptions::new().app_id(ID).display_name("bbar").arg(BACKGROUND)
}

/// What the user opened before and the settings live here.
fn folder() -> PathBuf {
    let folder = std::env::var_os("BBAR_DATA").map(PathBuf::from).or_else(|| Some(dirs::data_local_dir()?.join("bbar"))).unwrap_or_default();
    // Without the folder nothing is kept, and the window says so once there is something to keep. The one inside is for
    // the user's own commands, and bbar puts nothing in it.
    let _ = std::fs::create_dir_all(folder.join("commands"));
    folder
}

/// Lets bbar notify under its own name and icon. A Mac takes both from the bundle.
fn register() {
    let icon = folder().join("icon.png");
    if !icon.exists() {
        let _ = std::fs::write(&icon, include_bytes!("../assets/icon.png"));
    }
    // Without it the window says what a notification would.
    let _ = rune_notify::register(&rune_notify::Identity::new(ID, "bbar").icon(icon));
}

fn tray(app: AppHandle<State>) -> Result<Tray, String> {
    let icon = TrayIcon::from_png_resized(include_bytes!("../assets/icon.png"), 32).map_err(|e| e.to_string())?;
    let menu = vec![TrayItem::action("open", "Open bbar"), TrayItem::Separator, TrayItem::action("quit", "Quit")];
    let spec = TraySpec::new("bbar", "bbar", icon).tooltip("bbar").menu(menu);
    Tray::new(spec, move |event| match event {
        TrayEvent::Menu(id) if id == "quit" => app.update(|_, tx| tx.quit()),
        TrayEvent::Activate { .. } | TrayEvent::Menu(_) => app.update(|s, tx| s.show(tx)),
        _ => {}
    })
    .map_err(|e| e.to_string())
}

fn app() -> App<State> {
    let app = App::new(AppSpec {
        min_size: Some((theme::WIDTH, theme::HEIGHT)),
        setup: Some(State::start),
        poll: Some(|s: &mut State, _, tx| s.poll(tx)),
        ..AppSpec::new("bbar", (theme::WIDTH, theme::HEIGHT), || State::new(&folder()), view::view)
    })
    .window_options(WindowOptions::default().borderless(true).resizable(false).visible(false).always_on_top(true).windows(|w| w.undecorated_shadow(true).skip_taskbar(true)))
    // The processor draws this window as fast, and the graphics driver alone would take 100 MB.
    .cpu_first(CpuFirst::Only)
    .keep_running()
    // Ctrl alone shows the numbers of the rows.
    .modifier_keys()
    .on_window(|window| {
        let _ = window.with_raw_handle(|handle| {
            if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                desktop::stop_fading(handle.hwnd.get());
            }
        });
    })
    .on_clipboard_change(State::on_clipboard)
    .on_quit(|s, _| s.finish_saving())
    .on_focus(|s, is_focused, tx| s.on_focus(is_focused, tx))
    .on_reopen(|s, _, tx| {
        s.show(tx);
        true
    });
    let handle = app.handle();
    // Rune's `after_presented` would do, but it only answers the first time that the window opens.
    app.on_frame_drawn(move |window| {
        if window.state.is_outdated {
            handle.update(|s, tx| s.look_again(tx));
        }
    })
}

fn main() {
    // A debug build runs beside the installed program, and without a window when Rune's `--script` asks for that.
    if !cfg!(debug_assertions) && !rune::single_instance(ID) {
        return;
    }
    register();
    let is_background = std::env::args().any(|arg| arg == BACKGROUND);
    let app = app();
    let handle = app.handle();
    app.on_ready(move |_| {
        let app = handle.clone();
        handle.update(move |s, tx| {
            s.app = Some(app.clone());
            let keys = s.model.hotkey.clone();
            let is_free = s.listen(&keys);
            s.listen_to_all(tx);
            s.tray = tray(app).ok();
            // Without its hotkey the program would seem not to run at all.
            if !is_background || !is_free {
                s.show(tx);
            }
            if !is_free {
                s.on("hotkey-taken", &keys.to_lowercase(), tx);
            }
        });
    })
    .run();
}
