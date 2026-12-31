//! bbar: opens apps, files and commands from the keyboard.
//!
//! Blood decides what to show (`core/`), blood-tree or Spotlight finds the files, and this crate draws the window with Rune.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
#[cfg_attr(target_os = "macos", path = "mac/desktop.rs")]
mod desktop;
#[cfg_attr(target_os = "macos", path = "mac/files.rs")]
mod files;
mod icons;
mod letters;
#[cfg(target_os = "macos")]
#[path = "mac/keychain.rs"]
mod keychain;
#[cfg(target_os = "macos")]
#[path = "mac/workspace.rs"]
mod workspace;
#[cfg_attr(target_os = "macos", path = "mac/others.rs")]
mod others;
mod preview;
#[cfg_attr(target_os = "macos", path = "mac/processes.rs")]
mod processes;
mod scripts;
mod settings;
mod state;
mod theme;
#[cfg_attr(target_os = "macos", path = "mac/typist.rs")]
mod typist;
mod vault;
mod view;

use std::path::PathBuf;

use rune::login_item::LoginItemOptions;
#[cfg(windows)]
use rune::raw_window_handle::RawWindowHandle;
use rune::{App, AppHandle, AppSpec, CpuFirst, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, WindowOptions};

use state::State;

/// Starts without showing the window.
const BACKGROUND: &str = "--background";
const ID: &str = "dev.aquitano.bbar";
/// Tells Rune what draws the windows of a program.
pub const DRAWS_ON: &str = "RUNE_CPU_FIRST";

pub fn login() -> LoginItemOptions {
    // Windows uses the argument. macOS registers the app itself and sends a launch event.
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
    let menu = vec![TrayItem::action("open", "Open bbar"), TrayItem::action("settings", "Settings…"), TrayItem::Separator, TrayItem::action("quit", "Quit")];
    let spec = TraySpec::new("bbar", "bbar", icon).tooltip("bbar").menu(menu);
    Tray::new(spec, move |event| match event {
        TrayEvent::Menu(id) if id == "quit" => app.update(|_, tx| tx.quit()),
        TrayEvent::Menu(id) if id == "settings" => app.update(|s, tx| s.open_settings("general", tx)),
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
        scenes: settings::SCENES,
        ..AppSpec::new("bbar", (theme::WIDTH, theme::HEIGHT), || State::new(&folder()), view::view)
    })
    .window_options(window_options())
    // The processor draws this window as fast, and the graphics driver alone would take 100 MB.
    .cpu_first(CpuFirst::Only)
    .keep_running()
    // Ctrl alone shows the numbers of the rows.
    .modifier_keys()
    .on_window_event(|s, event, _| {
        if let Some(first) = s.settings.as_mut().and_then(|w| w.first.as_mut()) {
            first.pointer(event);
        }
        false
    })
    .on_clipboard_change(State::on_clipboard)
    .on_quit(|s, _| s.finish_saving())
    .on_focus(|s, is_focused, tx| s.on_focus(is_focused, tx))
    .on_reopen(|s, _, tx| {
        s.show(tx);
        true
    });
    #[cfg(windows)]
    let app = app.on_window(|window| {
        let _ = window.with_raw_handle(|handle| {
            if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                desktop::stop_fading(handle.hwnd.get());
            }
        });
    });
    // No Dock icon, and the program in front keeps the keys when bbar starts.
    #[cfg(target_os = "macos")]
    let app = app.accessory();
    let handle = app.handle();
    // Rune's `after_presented` would do, but it only answers the first time that the window opens.
    app.on_frame_drawn(move |window| {
        if window.state.is_outdated {
            handle.update(|s, _| s.look_again());
        }
    })
}

#[cfg(windows)]
fn window_options() -> WindowOptions {
    WindowOptions::default().borderless(true).resizable(false).visible(false).always_on_top(true).windows(|w| w.undecorated_shadow(true).skip_taskbar(true))
}

/// A window that takes the keys while the program behind it stays the one in front.
#[cfg(target_os = "macos")]
fn window_options() -> WindowOptions {
    WindowOptions::launcher_panel().always_on_top(true).macos(|m| m.shadow(true).corner_radius(16.0))
}

fn main() {
    // Shared windows have no cpu_first option. Only the first steps need video surfaces.
    // Debug builds can replay them from Settings.
    let data = folder();
    let settings = std::fs::read_to_string(data.join("settings.txt"));
    let new = settings.as_ref().map_or_else(|_| !data.join("bbar.txt").exists(), |s| s.lines().any(|line| line == "setup\topen"));
    if !new && !cfg!(debug_assertions) {
        // SAFETY: no other thread is running yet.
        unsafe { std::env::set_var(DRAWS_ON, "only") };
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        // Leave Rune's CPU fallback in place on Intel Macs.
        // SAFETY: no other thread is running yet.
        unsafe { std::env::set_var(DRAWS_ON, "gpu") };
    }
    // A debug build runs beside the installed program, and without a window when Rune's `--script` asks for that.
    if !cfg!(debug_assertions) && !rune::single_instance(ID) {
        return;
    }
    // Direct executable launches bypass Launch Services' single-instance check.
    // Hold the data folder open and locked until exit. A missing folder still allows an in-memory session.
    #[cfg(target_os = "macos")]
    let instance = std::fs::File::open(folder()).ok();
    #[cfg(target_os = "macos")]
    if !cfg!(debug_assertions) && instance.as_ref().is_some_and(|file| matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))) {
        return;
    }
    if cfg!(windows) {
        register();
    }
    // Rune sets the variable for a process that follows on another (`first::let_go`).
    let is_background = std::env::args().any(|arg| arg == BACKGROUND) || std::env::var_os("RUNE_RELAUNCH_AFTER").is_some();
    #[cfg(target_os = "macos")]
    let login_launch = desktop::watch_launch();
    let app = app();
    let handle = app.handle();
    app.on_ready(move |_| {
        #[cfg(target_os = "macos")]
        let is_background = is_background || login_launch.get() == Some(&true);
        let app = handle.clone();
        handle.update(move |s, tx| {
            s.app = Some(app.clone());
            app.set_color_scheme(s.model.scheme());
            let keys = s.model.hotkey.clone();
            let is_free = s.listen(&keys);
            s.listen_to_all(tx);
            s.tray = tray(app).ok();
            // Without its hotkey the program would seem not to run at all.
            if (!is_background || !is_free) && s.settings.is_none() {
                s.show(tx);
            }
            if !is_free {
                s.on("hotkey-taken", &keys, tx);
            }
        });
    })
    .run();
}
