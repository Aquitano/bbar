//! Connects the window to the core: passes on what the user does, and carries out what comes back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(windows)]
use blood_tree_engine::actions;
use rune::login_item::LoginItemStatus;
use rune::{Align, AppHandle, ClipboardContent, DisplayTarget, Image, Key, KeyEvent, Latest, Modifier, OverlayPlacement, ScreenEdge, ShortcutId, TextEdit, Tray, Tx, Waker};
use rune_notify::{Notification, Urgency};

use crate::core::{self, Core, Model, Row, now};
#[cfg(target_os = "macos")]
use crate::desktop as actions;
use crate::icons::Shell;
use crate::settings::{self, Window};
use crate::typist::Watcher;
use crate::vault::{self, Job, Vault};
use crate::{desktop, files, letters, others, processes, scripts, theme};
#[cfg(target_os = "macos")]
use crate::workspace;

#[cfg(target_os = "macos")]
use others::Target;
#[cfg(windows)]
type Target = isize;

/// The keys of the search field, the list, and the field and list of the action panel.
pub const FIELD: &str = "query";
pub const LIST: &str = "list";
pub const PANEL_FIELD: &str = "action-query";
pub const PANEL_LIST: &str = "actions";
pub const PREVIEW: &str = "preview";

/// Letters that come at once ask blood-tree once. It answers most searches in 5 to 10 ms, so each other letter can ask.
const PAUSE: Duration = Duration::from_millis(10);
/// How old the list of apps may be when the window opens. Reading it takes a moment on another thread.
const FRESH: Duration = Duration::from_secs(60);
/// How long Ctrl is held before the rows show their numbers, so that Ctrl+K does not make them flash.
const HELD: Duration = Duration::from_millis(300);
/// What the core calls `ctrl`.
const CTRL: [Modifier; 2] = if cfg!(target_os = "macos") { [Modifier::SuperLeft, Modifier::SuperRight] } else { [Modifier::ControlLeft, Modifier::ControlRight] };
/// As long as Windows waits for the second click of two.
pub const DOUBLE: Duration = Duration::from_millis(500);
/// From the top of the screen to the window, where the whole window fits below it.
const MARGIN: f32 = 170.0;
/// How long a program may take to paste a snippet before the clipboard gets back what was in it.
const LENT: Duration = Duration::from_secs(1);
/// Longer snippets are pasted, because some programs drop keys that come too fast.
const LONGEST_TYPED: usize = 200;

/// Whether the window is open. The threads that follow the keyboard and paste have to know, too.
static IS_SHOWN: AtomicBool = AtomicBool::new(false);

pub fn is_shown() -> bool {
    IS_SHOWN.load(Ordering::Relaxed)
}

pub struct State {
    folder: PathBuf,
    core: Core,
    pub model: Model,
    pub app: Option<AppHandle<State>>,
    pub shell: Option<Shell>,
    pub query: TextEdit,
    pub action_query: TextEdit,
    search: Latest<String>,
    apps: Latest<String>,
    apps_read: Option<Instant>,
    /// Whether the window opened and has not looked yet for what changed while it was hidden.
    pub is_outdated: bool,
    /// The window that was in front before bbar, which is where to paste.
    before: Option<Target>,
    /// Whether the core wants to know what is copied. It says so at the start.
    follows: bool,
    /// When something was clicked last.
    pressed: Option<Instant>,
    hotkey: Option<ShortcutId>,
    /// The hotkeys of single rows.
    shortcuts: HashMap<String, ShortcutId>,
    windows: Latest<String>,
    vault: Vault,
    /// Writes the last file that changed, after those before it.
    saving: Option<JoinHandle<()>>,
    /// How often each file was saved. If a later save works, nobody has to know that this one did not.
    saves: HashMap<String, u32>,
    typist: Option<Watcher>,
    /// The image beside the list, under the name of its file.
    picture: Option<(String, Option<Image>)>,
    pictures: Latest<Option<(u32, u32, Vec<u8>)>>,
    /// The number of the clipboard with a snippet on it, and what was there before.
    lent: Option<(u32, ClipboardContent)>,
    /// When the rows show their numbers, while Ctrl is held for that, and whether they do.
    numbers_due: Option<f64>,
    pub has_numbers: bool,
    pub tray: Option<Tray>,
    /// The settings window, while it is open.
    pub settings: Option<Window>,
    #[cfg(target_os = "macos")]
    workspace: Option<workspace::Watcher>,
    /// Held while a thread waits for the next timer. Without it the thread ends.
    waits: Option<Arc<()>>,
}

fn field() -> TextEdit {
    let mut field = TextEdit::new("");
    field.focused = true;
    field
}

/// The core with everything that is on the disk. Whatever is copied before the history is there would replace it.
fn open(folder: &Path, vault: &mut Vault) -> Core {
    let new = || Core::open(folder, &desktop::currency(), desktop::has_decimal_comma());
    let mut core = new();
    core.on("clips", &vault.history());
    // A history that stops the core would stop it at every start.
    if core.model().is_some() { core } else { new() }
}

impl State {
    pub fn new(folder: &Path) -> State {
        let mut vault = Vault::open(folder);
        let mut core = open(folder, &mut vault);
        State {
            folder: folder.to_owned(),
            model: core.model().unwrap_or_default(),
            core,
            app: None,
            shell: None,
            query: field(),
            action_query: field(),
            search: Latest::default().debounce(PAUSE),
            apps: Latest::default(),
            apps_read: None,
            is_outdated: false,
            before: None,
            follows: false,
            pressed: None,
            hotkey: None,
            shortcuts: HashMap::new(),
            windows: Latest::default(),
            vault,
            saving: None,
            saves: HashMap::new(),
            typist: None,
            picture: None,
            pictures: Latest::default(),
            lent: None,
            numbers_due: None,
            has_numbers: false,
            tray: None,
            settings: None,
            #[cfg(target_os = "macos")]
            workspace: None,
            waits: None,
        }
    }

    pub fn start(&mut self, waker: Waker) {
        self.search.set_waker(waker.clone());
        self.apps.set_waker(waker.clone());
        self.windows.set_waker(waker.clone());
        self.pictures.set_waker(waker.clone());
        self.shell = Some(Shell::new(waker));
        self.read_apps();
    }

    /// Everything that has to work before the window opens for the first time.
    pub fn listen_to_all(&mut self, tx: &mut Tx) {
        if let Some(app) = self.app.clone() {
            self.typist = Watcher::start(move |letters, text| {
                let target = others::in_front();
                others::erase(letters);
                if text.len() <= LONGEST_TYPED && !text.contains(['\n', '\r']) {
                    others::write(&text);
                } else {
                    app.update(move |s, tx| s.lend(text, target, tx));
                }
            });
        }
        self.on("workspaces", &desktop::workspaces_snapshot(), tx);
        #[cfg(target_os = "macos")]
        {
            self.workspace = workspace::start();
        }
        if let Some(app) = self.app.clone() {
            letters::start(move |event, text| {
                app.update(move |s: &mut State, tx| {
                    if event == "letters" && s.settings.as_ref().is_some_and(|w| w.settings.step == 3 && w.is_in_front) {
                        // The exercise already shows the letters. Keep it in front during the hold.
                        s.on("windows", &text, tx);
                        return;
                    }
                    // The list only comes while the key is still held and nothing else is open.
                    if event != "letters" || letters::is_held() && !is_shown() {
                        s.on(event, &text, tx);
                    }
                });
            });
        }
        self.on("start", "", tx);
    }

    fn read_apps(&mut self) {
        self.apps_read = Some(Instant::now());
        self.apps.request((), |()| desktop::apps());
    }

    /// Takes in what other threads have finished. Returns whether something looks different now.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut is_new = self.shell.as_mut().is_some_and(Shell::poll);
        if self.numbers_due.take_if(|due| *due <= tx.clock()).is_some() {
            self.has_numbers = true;
            is_new = true;
        }
        let mut apps = self.apps.take();
        if apps.as_ref().is_some_and(String::is_empty) {
            // Windows could not tell. The last list stays, and the next time the window opens asks again.
            (apps, self.apps_read) = (None, None);
        }
        for (event, answer) in [("apps", apps), ("files", self.search.take()), ("windows", self.windows.take())] {
            if let Some(answer) = answer {
                self.on(event, &answer, tx);
                is_new = true;
                if event == "apps" {
                    self.fetch_icons();
                }
            }
        }
        if let Some(picture) = self.pictures.take()
            && let (Some((_, image)), Some(shell)) = (&mut self.picture, &self.shell)
        {
            *image = picture.map(|(width, height, pixels)| shell.image(width, height, pixels));
            is_new = true;
        }
        is_new
    }

    /// Asks for the icons of the rows in sight. The first time the window opens they would come after it.
    fn fetch_icons(&self) {
        let Some(shell) = &self.shell else { return };
        let (_, scale) = others::display_under_pointer();
        for row in self.model.rows.iter().take(theme::ROWS) {
            shell.of(row, scale);
        }
    }

    /// Tells the core about an event and does what it says. Returns whether a key is used up.
    pub fn on(&mut self, event: &str, text: &str, tx: &mut Tx) -> bool {
        let effects = self.core.on(event, text);
        let Some(model) = self.core.model() else { return self.start_again(tx) };
        if model.theme != self.model.theme && let Some(app) = &self.app {
            app.set_color_scheme(model.scheme());
        }
        self.model = model;
        if let Some(window) = &mut self.settings {
            window.refresh(self.core.settings());
            if let Some(first) = &mut window.first && (window.settings.step != 3 || window.is_in_front) {
                if event == "hotkey-set" || self.hotkey.is_some() {
                    first.conflict = None;
                } else if event == "hotkey-taken" && text == window.settings.hotkey {
                    first.conflict = Some(window.settings.notice.clone());
                }
                first.action(&window.settings, event, text, &effects, self.app.as_ref());
            }
            letters::recording(window.settings.records == "letters-key");
        }
        self.read_picture();
        // A launcher that glides is a launcher that waits. In the settings it helps to see what moved.
        if is_shown() || self.settings.is_none() {
            tx.instant();
        }
        if self.model.is_panel_open && matches!(event, "key" | "held" | "typed-action" | "panel")
            && let Some(action) = self.model.actions.get(self.model.selected_action)
        {
            tx.scroll_into_view_in(PANEL_LIST, format!("action-{}", action.title));
        }
        let mut is_used = false;
        for effect in &effects {
            let field = |at: usize| effect.get(at).map_or("", String::as_str);
            match field(0) {
                "used" => is_used = true,
                "find" => self.search.request(field(1).to_owned(), |query| files::find(&query)),
                "stop" => self.search.cancel(),
                "clear" => self.query = self::field(),
                "focus" => {
                    self.action_query = self::field();
                    tx.focus_when_shown(if field(1) == "actions" { PANEL_FIELD } else { FIELD }, false);
                }
                "scroll" => {
                    if let Some(key) = self.row_key(self.model.selected) {
                        tx.scroll_into_view_in(LIST, key);
                    }
                }
                "copy" => tx.copy(field(1)),
                "show" => self.show(tx),
                "hide" => self.hide(tx),
                "put" => self.put(field(1) == "paste", field(2), field(3), field(4), tx),
                "window" if field(1) == "close" => {
                    #[cfg(windows)]
                    others::close(field(2));
                    #[cfg(target_os = "macos")]
                    if let Err(error) = others::close(field(2)) {
                        self.windows.request((), |()| others::apps());
                        self.on("failed", error, tx);
                    }
                }
                "window" => others::switch(field(2)),
                "listen" => self.listen_for(field(1), tx),
                "unlisten" => {
                    if let (Some(id), Some(app)) = (self.shortcuts.remove(field(1)), &self.app) {
                        let _ = app.unregister_shortcut(id);
                    }
                }
                "follow" => self.follows = field(1) == "on",
                "processes" => self.list_processes(None),
                "end" => self.list_processes(Some([field(1).to_owned(), field(2).to_owned(), field(3).to_owned()])),
                "learn" => {
                    if let Some(typist) = &self.typist {
                        typist.learn(field(1).to_owned());
                    }
                }
                "keep" => {
                    if let Some(old) = self.vault.keep(field(1).to_owned()) {
                        self.on("clips", &old, tx);
                    }
                }
                "save" => self.save(field(1).to_owned(), field(2).to_owned()),
                "forget" => self.vault.forget(),
                "drop" => self.vault.send(Job::Drop(field(1).to_owned())),
                "wake" => self.wake_at(field(1)),
                "notify" => self.notify(field(1), field(2)),
                "get" => self.get(field(1).to_owned(), field(2).to_owned()),
                "quit" => tx.quit(),
                "autostart" => self.toggle_autostart(tx),
                #[cfg(windows)]
                "blood-tree" if field(1) == "quiet" => _ = std::thread::spawn(files::start_unseen),
                "blood-tree" => {
                    if let Err(error) = files::start() {
                        self.on("failed", &format!("blood-tree did not start. {error}"), tx);
                    }
                }
                "hotkey" => self.change_hotkey(field(1), tx),
                "script" => self.run_script([1, 2, 3, 4].map(|at| field(at).to_owned())),
                "run" => self.run(field(1).to_owned(), field(2).to_owned(), field(3).to_owned()),
                "letters" if field(1) == "peek" => letters::peek(),
                "letters" => {
                    #[cfg(target_os = "macos")]
                    if field(1) == "on" {
                        // macOS asks for it once, and bbar hears the keys as soon as it is there.
                        others::is_trusted(true);
                    }
                    letters::turn(field(1) == "on", field(2));
                    if let Some(typist) = &self.typist {
                        typist.hook_again();
                    }
                }
                "settings" => self.open_settings(field(1), tx),
                "workspace" => self.run_workspace(field(1).to_owned(), field(2).to_owned()),
                other => debug_assert!(false, "{other} is no effect"),
            }
        }
        is_used
    }

    /// Opens the settings window, or brings it to the front.
    pub fn open_settings(&mut self, page: &str, tx: &mut Tx) {
        // At the first start nobody has pressed anything here yet, and the window would come up behind the others.
        #[cfg(windows)]
        others::earn_front();
        self.core.on("settings-page", page);
        if let Some(window) = &mut self.settings {
            window.visit(page);
            tx.focus_window(settings::WINDOW);
        } else {
            let mut window = Window::new(self.core.settings(), page);
            window.handle = Some(tx.open_shared_window(settings::spec()));
            self.settings = Some(window);
        }
        self.windows.request((), |()| others::apps());
        self.on("autostart", starts_itself(), tx);
    }

    /// Fetch only the snippet being edited. The list carries a short preview.
    pub fn snippet_text(&mut self, keyword: &str) -> Option<String> {
        let response = self.core.on("snippet-text", keyword);
        response.first()?.get(1).map(|body| core::unescape(body))
    }

    pub fn open_resource(&mut self, id: &str, title: &str) {
        let target = match id {
            "data-folder" => self.folder.to_string_lossy().into_owned(),
            "commands-folder" => self.folder.join("commands").to_string_lossy().into_owned(),
            "project" => "https://github.com/Aquitano/bbar".into(),
            "licence" => "https://github.com/Aquitano/bbar/blob/main/LICENSE".into(),
            _ => return,
        };
        self.run("open".into(), target, title.into());
    }

    /// The settings without a window, for a picture of them.
    pub fn show_settings(&mut self, page: &str, step: usize) {
        self.core.on("windows", &others::apps());
        self.core.on("set", &format!("step\t\t{step}"));
        self.core.on("settings-page", page);
        self.settings = Some(Window::new(self.core.settings(), page));
    }

    /// Draw a settings interaction through the same model as a real click.
    pub fn letters_scene(&mut self, action: &str) {
        self.show_settings("letters", 0);
        self.core.on("set", action);
        self.settings = Some(Window::new(self.core.settings(), "letters"));
    }

    /// Exercise the launcher's Remove action without applying any save effects.
    pub fn removed_scene(&mut self) {
        self.core.on("letters", "1\tPlaylist\tSpotify\tC:\\spotify.exe\n2\tShell\tTerminal\tC:\\wt.exe\n");
        self.core.on("key", "ctrl+shift+x");
        self.model = self.core.model().unwrap_or_default();
    }

    /// Tells the core what the user does in the settings window. `Session.set` in `core/settings.blood` lists the verbs.
    pub fn set(&mut self, verb: &str, id: &str, value: &str, tx: &mut Tx) {
        if verb == "step" && value == "3" && self.app.is_some() {
            // Include the window they just opened in the exercise.
            self.windows.request((), |()| others::apps());
        }
        self.on("set", &format!("{verb}\t{id}\t{value}"), tx);
    }

    /// Leaves the setting that still waits for keys.
    pub fn stop_recording(&mut self, tx: &mut Tx) {
        self.set("record", "", "", tx);
    }

    /// Leaves the settings for the search bar, with something typed in it.
    pub fn leave_settings(&mut self, typed: &str, tx: &mut Tx) {
        self.set("step", "", "0", tx);
        tx.close_window();
        self.show(tx);
        if !typed.is_empty() {
            self.query = TextEdit::new(typed);
            self.query.focused = true;
            self.on("example", typed, tx);
        }
    }

    /// The hotkey of bbar. The settings can wait for it, too.
    pub(crate) fn on_hotkey(&mut self, tx: &mut Tx) {
        match &mut self.settings {
            Some(window) if !window.settings.records.is_empty() && window.settings.records != "add-app" => {
                // Releasing the hotkey must not record its modifiers as a second attempt.
                window.reset_recording();
                let keys = window.settings.hotkey.clone();
                self.set("key", "", &keys, tx);
            }
            Some(window) if window.settings.step == 1 => {
                // Rune reports None for a hidden window. Open both restores and activates it.
                if let Some(handle) = &window.handle && (!window.is_in_front || handle.is_minimized() != Some(false)) {
                    #[cfg(windows)]
                    others::earn_front();
                    handle.open();
                }
                settings::first::press(self, tx);
            }
            Some(window) if window.settings.step == 4 && window.is_in_front => {
                if let Some(handle) = &window.handle { handle.close(); }
                self.set("step", "", "0", tx);
                self.show(tx);
            }
            _ if is_shown() => self.hide(tx),
            _ => self.show(tx),
        }
    }

    /// Writes a file on another thread, because the disk can take a second.
    fn save(&mut self, file: String, text: String) {
        let (before, app) = (self.saving.take(), self.app.clone());
        let count = self.saves.entry(file.clone()).or_default();
        *count += 1;
        let count = *count;
        self.saving = Some(std::thread::spawn(move || {
            _ = before.map(JoinHandle::join);
            if !core::save(&file, &text)
                && let Some(app) = app
            {
                app.update(move |s, tx| {
                    if s.saves.get(&file) == Some(&count) {
                        s.on("failed", "This could not be saved, so bbar forgets it when it ends", tx);
                    }
                });
            }
        }));
    }

    /// Waits until everything is written.
    pub fn finish_saving(&mut self) {
        _ = self.saving.take().map(JoinHandle::join);
    }

    /// Opens another core after a mistake stopped the last one, or the window would stay empty. All it needs is on the
    /// disk or can be read again. What was typed goes, because it may be what the mistake is about.
    fn start_again(&mut self, tx: &mut Tx) -> bool {
        self.finish_saving();
        self.core = open(&self.folder, &mut self.vault);
        self.query = field();
        self.search.cancel();
        self.windows.request((), |()| others::apps());
        self.read_apps();
        self.core.on("workspaces", &desktop::workspaces_snapshot());
        tx.focus_when_shown(FIELD, false);
        // Not through `on`, which would come back here for as long as this fails.
        self.core.on("autostart", starts_itself());
        self.core.on("failed", "bbar tripped over this and started again");
        self.model = self.core.model().unwrap_or_default();
        self.read_picture();
        true
    }

    pub fn on_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        // Any other key means that Ctrl was for that one. AltGr is Ctrl and then Alt.
        let is_ctrl = matches!(event.key, Key::Modifier { modifier, pressed: true } if CTRL.contains(&modifier));
        self.has_numbers = false;
        self.numbers_due = (is_ctrl && !self.model.is_panel_open).then(|| tx.clock() + HELD.as_secs_f64());
        if let Some(due) = self.numbers_due {
            tx.wake_at(due);
        }
        let kind = if tx.key_repeat() { "held" } else { "key" };
        keys(event, tx).is_some_and(|keys| self.on(kind, &keys, tx))
    }

    /// Does what a click on a row or an action does. The second one of a double click is not an answer to anything.
    pub fn press(&mut self, event: &str, index: usize, tx: &mut Tx) {
        if self.pressed.replace(Instant::now()).is_none_or(|last| last.elapsed() > DOUBLE) {
            self.on(event, &index.to_string(), tx);
        }
    }

    /// The title of a row with the byte 1 around the letters that were typed, if it is there because of them.
    pub fn marked(&self, row: &Row) -> Option<String> {
        if matches!(row.kind.as_str(), "web" | "prompt") { None } else { self.core.marked(&row.title) }
    }

    /// Unique even if the same path comes twice.
    pub fn row_key(&self, index: usize) -> Option<String> {
        self.model.rows.get(index).map(|row| format!("{index}:{}", row.id))
    }

    /// Works on another thread, because Windows can take seconds. The window only comes back when it fails.
    fn run(&mut self, action: String, target: String, title: String) {
        // The window with the properties closes with the thread that opened it. On a Mac it belongs to Finder.
        let is_window = cfg!(windows) && action == "properties";
        let Some(app) = self.app.clone() else { return };
        desktop::let_others_in_front();
        let work = move |app: AppHandle<State>| {
            let Err(error) = perform(&action, &target) else { return };
            app.update(move |s, tx| {
                s.show(tx);
                s.on("failed", &format!("{title} did not open. {error}"), tx);
            });
        };
        if is_window { work(app) } else { std::thread::spawn(move || work(app)); }
    }

    /// Executes a native app shortcut or workspace action away from the UI thread.
    fn run_workspace(&self, kind: String, letter: String) {
        let Some(app) = self.app.clone() else { return };
        std::thread::spawn(move || {
            if let Err(error) = desktop::workspace(&kind, &letter) {
                app.update(move |s, tx| {
                    s.show(tx);
                    s.on("failed", &format!("Workspace action failed. {error}"), tx);
                });
            }
        });
    }

    /// Runs a file with a program, and tells the core what it wrote if that is for something.
    fn run_script(&self, [file, runner, output, title]: [String; 4]) {
        desktop::let_others_in_front();
        let Some(app) = self.app.clone() else { return };
        let before = self.before;
        std::thread::spawn(move || {
            let result = scripts::run(Path::new(&file), &runner, !output.is_empty());
            app.update(move |s, tx| match result {
                Ok(_) if output.is_empty() => {}
                Ok(text) => {
                    s.before = before;
                    s.on("wrote", &format!("{output}\t{title}\n{text}"), tx);
                }
                Err(error) => {
                    s.show(tx);
                    s.on("failed", &format!("{title} did not work. {error}"), tx);
                }
            });
        });
    }

    /// Lists what runs, after stopping a program: its file, a port or nothing, and its name.
    fn list_processes(&self, stopped: Option<[String; 3]>) {
        let Some(app) = self.app.clone() else { return };
        std::thread::spawn(move || {
            let result = stopped.map(|[file, port, title]| match processes::end(&file, &port) {
                Ok(true) => ("say", format!("{title} was stopped")),
                Ok(false) => ("say", format!("{title} had already stopped")),
                Err(error) => ("failed", format!("{title} still runs. {error}")),
            });
            let list = processes::list();
            app.update(move |s, tx| {
                s.on("processes", &list, tx);
                // Once the window is hidden, it would be about something long forgotten.
                if let Some((event, text)) = result.filter(|_| is_shown()) {
                    s.on(event, &text, tx);
                }
            });
        });
    }

    /// Sends `due` at that time, in seconds since 1970. Another time takes the place of the last one, and none ends it.
    fn wake_at(&mut self, at: &str) {
        let waits = Arc::new(());
        let is_wanted = Arc::downgrade(&waits);
        self.waits = Some(waits);
        let (Ok(at), Some(app)) = (at.parse::<u64>(), self.app.clone()) else { return };
        std::thread::spawn(move || {
            while is_wanted.strong_count() > 0 {
                if now() >= at {
                    return app.update(|s, tx| _ = s.on("due", "", tx));
                }
                // Not in one piece, which would leave out the time that the computer sleeps.
                std::thread::sleep(Duration::from_secs(at.saturating_sub(now()).min(5)).max(Duration::from_millis(100)));
            }
        });
    }

    /// On another thread, because the system can take a moment. If the user does not let bbar notify, its window says it.
    fn notify(&self, title: &str, text: &str) {
        let Some(app) = self.app.clone() else { return };
        let notice = format!("{title}: {text}");
        let notification = Notification::new(format!("{notice} {}", now()), title).body(text).sound(true).urgency(Urgency::TimeSensitive);
        std::thread::spawn(move || {
            if !rune_notify::post(&notification) {
                app.update(move |s, tx| {
                    s.show(tx);
                    s.on("say", &notice, tx);
                });
            }
        });
    }

    fn get(&self, event: String, address: String) {
        let Some(app) = self.app.clone() else { return };
        std::thread::spawn(move || {
            let answer = desktop::get(&address);
            app.update(move |s, tx| _ = s.on(&event, &answer, tx));
        });
    }

    /// Puts something on the clipboard, and pastes it into the window that was in front before.
    fn put(&mut self, is_paste: bool, kind: &str, file: &str, text: &str, tx: &mut Tx) {
        let content = match kind {
            "files" => ClipboardContent::default().with_files(text.lines().map(PathBuf::from)),
            "image" => match vault::image(&self.vault.file(file)) {
                Some(image) => ClipboardContent::default().with_image(image),
                None => return,
            },
            "private" => others::private(ClipboardContent::new(text)),
            _ => ClipboardContent::new(text),
        };
        // After a slow script the user can be somewhere else, and then the text only waits on the clipboard.
        let is_paste = is_paste && (self.before.is_none() || others::is_ours_in_front() || others::in_front() == self.before);
        // It can be gone by now, as a menu or another launcher.
        let target = self.before.filter(|&window| others::is_there(window));
        let refusal = target.filter(|_| is_paste).and_then(others::refusal);
        let is_paste = is_paste && refusal.is_none();
        #[cfg(windows)]
        if let Some(target) = target.filter(|_| is_paste && !is_shown() && others::is_ours_in_front()) {
            // When a window hides, Windows picks the next one, and that can be another that always stays on top.
            others::switch(&target.to_string());
        }
        tx.copy_rich_then(content, move |_: &mut State, result, _| {
            if is_paste && result.is_ok() {
                std::thread::spawn(move || others::paste(target));
            }
        });
        if let Some(refusal) = refusal {
            let before = self.before;
            self.show(tx);
            // Showing it over itself knows none, and the user may try again.
            self.before = before;
            self.on("failed", &refusal, tx);
        }
    }

    /// Pastes a text without leaving it on the clipboard or in the history.
    fn lend(&mut self, text: String, target: Option<Target>, tx: &mut Tx) {
        if let Some(refusal) = target.and_then(others::refusal) {
            self.show(tx);
            self.on("failed", &refusal, tx);
            return;
        }
        tx.read_clipboard(move |s: &mut State, now, tx| {
            // A second snippet right after the first one finds that one on the clipboard.
            let before = s.lent.take().filter(|(number, _)| *number == others::clipboard_number()).map_or_else(|| now.clone(), |(_, before)| before);
            tx.copy_rich_then(others::private(ClipboardContent::new(text)), move |s: &mut State, result, _| {
                let (Ok(()), Some(app)) = (result, s.app.clone()) else { return };
                let number = others::clipboard_number();
                s.lent = Some((number, before));
                std::thread::spawn(move || {
                    others::paste(target);
                    std::thread::sleep(LENT);
                    app.update(move |s, tx| s.give_back(number, tx));
                });
            });
        });
    }

    /// Puts back what was on the clipboard, unless something newer is there.
    fn give_back(&mut self, number: u32, tx: &mut Tx) {
        let Some((_, before)) = self.lent.take_if(|(lent, _)| *lent == number) else { return };
        if others::clipboard_number() != number {
            return;
        }
        if before.is_empty() {
            others::empty_clipboard(number);
        } else {
            // Whoever keeps a history has seen it before, or was not meant to.
            tx.copy_rich(others::private(before));
        }
    }

    /// Another program, or bbar itself, copied something.
    pub fn on_clipboard(&mut self, tx: &mut Tx) {
        if !self.follows || others::is_private() {
            return;
        }
        let from = others::copied_from();
        tx.read_clipboard(move |s: &mut State, content, tx| {
            // Something private may have come in between.
            if others::is_private() {
                return;
            }
            if !content.files().is_empty() {
                let files: Vec<_> = content.files().iter().map(|file| file.to_string_lossy()).collect();
                s.on("clip", &format!("files\t{from}\n{}", files.join("\n")), tx);
            } else if !content.text().trim().is_empty() {
                s.on("clip", &format!("text\t{from}\n{}", content.text()), tx);
            } else if let (Some(image), Some(app)) = (content.image(), s.app.clone()) {
                let name = vault::name(image);
                let (width, height) = image.size();
                let clip = format!("image\t{from}\n{name} {width} × {height}");
                // Only then can it be shown and pasted.
                let is_there = move || app.update(move |s: &mut State, tx| _ = s.on("clip", &clip, tx));
                s.vault.send(Job::Image(name, image.clone(), Box::new(is_there)));
            }
        });
    }

    /// Reads the image that the model shows beside the list, and lets go of the last one.
    fn read_picture(&mut self) {
        let name = self.model.preview.as_ref().filter(|preview| preview.kind == "image").map(|preview| preview.body.clone());
        if name.as_ref() == self.picture.as_ref().map(|(name, _)| name) {
            return;
        }
        self.picture = name.map(|name| {
            self.pictures.request(self.vault.file(&name), |file| vault::preview(&file));
            (name, None)
        });
    }

    pub fn picture(&self) -> Option<&Image> {
        self.picture.as_ref()?.1.as_ref()
    }

    fn listen_for(&mut self, keys: &str, tx: &mut Tx) {
        let Some(app) = self.app.clone() else { return };
        let fired = keys.to_owned();
        let id = system_keys(keys).parse().ok().and_then(|shortcut| app.register_shortcut(shortcut, move |s: &mut State, tx| {
            if !is_shown() {
                s.before = others::in_front();
            }
            s.on("fired", &fired, tx);
        }).ok());
        match id {
            Some(id) => _ = self.shortcuts.insert(keys.to_owned(), id),
            None => _ = self.on("hotkey-taken", keys, tx),
        }
    }

    fn toggle_autostart(&mut self, tx: &mut Tx) {
        // A preview is not what should start with the computer, but its switch still has to move.
        if cfg!(debug_assertions) {
            PRETENDS.fetch_xor(true, Ordering::Relaxed);
            self.on("autostart", starts_itself(), tx);
            return;
        }
        let is_on = starts_itself() == "1";
        let done = if is_on { rune::login_item::disable_with(&crate::login()) } else { rune::login_item::enable_with(&crate::login()) };
        self.on("autostart", starts_itself(), tx);
        match done {
            Ok(LoginItemStatus::RequiresApproval) => self.on("failed", "First allow bbar in the system's list of programs that start with the login", tx),
            Ok(_) => self.on("say", if is_on { "bbar no longer starts by itself" } else { "bbar now starts by itself" }, tx),
            Err(error) => self.on("failed", &format!("That did not change. {error}"), tx),
        };
    }

    fn change_hotkey(&mut self, keys: &str, tx: &mut Tx) {
        let old = self.model.hotkey.clone();
        let is_free = self.listen(keys);
        if !is_free {
            // The old one worked before.
            self.listen(&old);
        }
        self.on(if is_free { "hotkey-set" } else { "hotkey-taken" }, keys, tx);
    }

    /// Opens the window with these keys instead of the last ones. Returns whether nobody else has them.
    pub fn listen(&mut self, keys: &str) -> bool {
        let Some(app) = &self.app else { return false };
        if let Some(old) = self.hotkey.take() {
            let _ = app.unregister_shortcut(old);
        }
        let Ok(shortcut) = system_keys(keys).parse() else { return false };
        self.hotkey = app.register_shortcut(shortcut, State::on_hotkey).ok();
        self.hotkey.is_some()
    }

    pub fn show(&mut self, tx: &mut Tx) {
        if !is_shown() && let Some(w) = &mut self.settings && let Some(first) = &mut w.first {
            first.opened(w.settings.step);
        }
        let Some(app) = self.app.clone() else { return };
        if !is_shown() {
            self.before = others::in_front().filter(|&window| others::stays(window));
        }
        IS_SHOWN.store(true, Ordering::Relaxed);
        // The first frame shows what is known, and what may have changed since then comes after it.
        self.is_outdated = true;
        tx.instant();
        tx.focus_when_shown(FIELD, false);
        app.place(DisplayTarget::UnderPointer, OverlayPlacement::Edge { edge: ScreenEdge::Top, margin: MARGIN.min(others::display_under_pointer().0 - theme::HEIGHT - theme::PAD).max(0.0), align: Align::Center, inset: 0.0 });
        app.open();
    }

    /// Brings everything up to date that can change while the window is hidden.
    pub fn look_again(&mut self) {
        if !std::mem::take(&mut self.is_outdated) {
            return;
        }
        self.windows.request((), |()| others::apps());
        self.core.on("workspaces", &desktop::workspaces_snapshot());
        self.model = self.core.model().unwrap_or_default();
        // The user can change it in the settings of the system, which can take a moment to say so.
        if let Some(app) = self.app.clone() {
            std::thread::spawn(move || {
                let answer = starts_itself();
                app.update(move |s, tx| _ = s.on("autostart", answer, tx));
            });
        }
        if let Some(typist) = &self.typist {
            typist.hook_again();
        }
        if self.apps_read.is_none_or(|read| read.elapsed() > FRESH) {
            self.read_apps();
        }
    }

    /// Hides the window and forgets what was typed, so that the next time starts clean.
    fn hide(&mut self, tx: &mut Tx) {
        if let Some(first) = self.settings.as_mut().and_then(|w| w.first.as_mut()) { first.closed(); }
        IS_SHOWN.store(false, Ordering::Relaxed);
        (self.numbers_due, self.has_numbers) = (None, false);
        self.query = field();
        self.search.cancel();
        self.on("hidden", "", tx);
        if let Some(shell) = &mut self.shell {
            shell.forget_files();
        }
        if let Some(app) = &self.app {
            app.hide();
        }
    }

    pub fn on_focus(&mut self, is_focused: bool, tx: &mut Tx) {
        if !is_focused && is_shown() {
            self.hide(tx);
        }
    }
}

/// Whether a debug build says that it starts with the computer.
static PRETENDS: AtomicBool = AtomicBool::new(false);

fn starts_itself() -> &'static str {
    if cfg!(debug_assertions) {
        return if PRETENDS.load(Ordering::Relaxed) { "1" } else { "0" };
    }
    if rune::login_item::status_with(&crate::login()).is_enabled() { "1" } else { "0" }
}

/// Does what a `run` effect says.
fn perform(action: &str, target: &str) -> Result<(), String> {
    let path = Path::new(target);
    let done = match action {
        "admin" => return desktop::open_as_admin(target),
        "usage" => return files::show((!target.is_empty()).then_some(path)),
        "reveal-app" => actions::reveal(&desktop::target_of(target).ok_or("Store apps have no file to show")?),
        "reveal" => actions::reveal(path),
        "terminal" => actions::terminal_here(path),
        "properties" => actions::properties(path),
        "trash" => actions::trash(&[path.to_owned()]),
        _ => match target.strip_prefix("os:") {
            Some(command) => return desktop::system(command),
            None => actions::open(path),
        },
    };
    done.map_err(|error| error.to_string())
}

/// The keys as the system has them. What the core calls `ctrl` is Cmd on a Mac.
fn system_keys(keys: &str) -> String {
    if cfg!(target_os = "macos") { keys.replace("ctrl+", "cmd+") } else { keys.to_owned() }
}

/// What is held and then the key, as the core and the hotkey have it: `ctrl+shift+c`.
pub fn keys(event: &KeyEvent, tx: &Tx) -> Option<String> {
    let key = match &event.key {
        Key::Command(' ') => "space".to_owned(),
        Key::Command(c) => c.to_string(),
        Key::Text(text) if text == " " => "space".to_owned(),
        Key::Text(text) => tx.key_base().map_or_else(|| text.to_lowercase(), |c| c.to_string()),
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Escape => "escape".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        _ => return None,
    };
    let mods = event.mods;
    // On a Mac both `cmd` and `logo` are Cmd.
    let held = [
        ("control+", cfg!(target_os = "macos") && mods.ctrl),
        ("ctrl+", mods.cmd || (cfg!(windows) && mods.ctrl)),
        ("alt+", mods.alt),
        ("super+", mods.logo && !cfg!(target_os = "macos")),
        ("shift+", mods.shift),
    ];
    Some(held.iter().filter(|(_, is_held)| *is_held).map(|(name, _)| *name).chain([key.as_str()]).collect())
}

#[cfg(test)]
mod tests {
    use rune::clipboard::{MemoryClipboard, memory};
    use rune::{Env, Runtime};

    use super::*;

    const DAY: u64 = 86400;

    /// bbar without a window, a tray or keys, and with a clipboard of its own.
    fn bbar(folder: &Path) -> (Runtime<State>, MemoryClipboard) {
        let clipboard = memory();
        let mut bbar = Runtime::new(State::new(folder), crate::view::view, (crate::theme::WIDTH, crate::theme::HEIGHT), Env::default());
        bbar.use_clipboard(&clipboard);
        (bbar, clipboard)
    }

    fn send(bbar: &mut Runtime<State>, events: &[(&str, &str)]) {
        for &(event, text) in events {
            bbar.update(|s, tx| _ = s.on(event, text, tx));
        }
    }

    /// Waits until the history on the disk is what it should be.
    fn is_kept(folder: &Path, is_right: impl Fn(&str) -> bool) -> bool {
        (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            is_right(&Vault::open(folder).history())
        })
    }

    #[test]
    fn what_is_copied_is_the_chosen_text_even_when_an_old_one_ends_then() {
        let folder = tempfile::tempdir().unwrap();
        let (mut bbar, clipboard) = bbar(folder.path());
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        // bbar forgets the second text when it hides, which is before it copies the first one.
        let history = format!("text\tA\t{now}\tchosen\ntext\tA\t{}\tsecret\n", now - 8 * DAY);
        send(&mut bbar, &[("clips", &history), ("typed", "clipboard history"), ("key", "enter"), ("key", "ctrl+enter")]);
        assert_eq!(clipboard.text().unwrap().as_str(), "chosen");
    }

    #[test]
    fn something_copied_while_bbar_starts_joins_the_history() {
        let folder = tempfile::tempdir().unwrap();
        let (mut first, _) = bbar(folder.path());
        send(&mut first, &[("clip", "text\tA\nold")]);
        assert!(is_kept(folder.path(), |history| history.contains("old")));
        let (mut second, _) = bbar(folder.path());
        send(&mut second, &[("clip", "text\tA\nnew")]);
        assert!(is_kept(folder.path(), |history| history.contains("new") && history.contains("old")));
    }

    /// Keeps everyone else from reading the file, as a backup or a virus scanner can.
    #[cfg(windows)]
    fn block(file: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::File::options().read(true).share_mode(0).open(file).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_history_that_cannot_be_read_at_the_start_is_not_lost() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clips").join("history");
        let (mut first, _) = bbar(folder.path());
        send(&mut first, &[("clip", "text\tA\nold"), ("clip", "text\tA\nboth")]);
        assert!(is_kept(folder.path(), |history| history.contains("both")));
        let before = std::fs::read(&file).unwrap();

        let blocked = block(&file);
        let (mut second, _) = bbar(folder.path());
        send(&mut second, &[("clip", "text\tB\nfirst")]);
        drop(blocked);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        send(&mut second, &[("clip", "text\tB\nboth")]);
        assert!(is_kept(folder.path(), |history| history.contains("first")));
        let history = Vault::open(folder.path()).history();
        let texts: Vec<_> = history.lines().map(|line| line.rsplit('\t').next().unwrap()).collect();
        assert_eq!(texts, ["both", "first", "old"]);
    }

    #[test]
    fn a_broken_history_moves_away_for_a_new_one_and_goes_when_all_is_cleared() {
        let folder = tempfile::tempdir().unwrap();
        let (file, broken) = (folder.path().join("clips").join("history"), folder.path().join("clips").join("history.broken"));
        drop(Vault::open(folder.path()));
        std::fs::write(&file, b"broken").unwrap();
        // There can be one from the last time.
        std::fs::write(&broken, b"older").unwrap();
        let (mut bbar, _) = bbar(folder.path());
        send(&mut bbar, &[("clip", "text\tA\nnew")]);
        assert!(is_kept(folder.path(), |history| history.contains("new")));
        assert_eq!(std::fs::read(&broken).unwrap(), b"broken");
        send(&mut bbar, &[("typed", "clear clipboard"), ("key", "enter"), ("key", "enter")]);
        assert!((0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            !broken.exists()
        }));
        assert!(is_kept(folder.path(), str::is_empty));
    }

    #[cfg(windows)]
    #[test]
    fn a_history_that_was_cleared_unread_does_not_come_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clips").join("history");
        let (mut first, _) = bbar(folder.path());
        send(&mut first, &[("clip", "text\tA\nold")]);
        assert!(is_kept(folder.path(), |history| history.contains("old")));
        let blocked = block(&file);
        let (mut second, _) = bbar(folder.path());
        send(&mut second, &[("typed", "clear clipboard"), ("key", "enter"), ("key", "enter")]);
        std::thread::sleep(Duration::from_millis(100));
        drop(blocked);
        assert!(is_kept(folder.path(), str::is_empty));
        send(&mut second, &[("clip", "text\tB\nnew")]);
        assert!(is_kept(folder.path(), |history| history.contains("new") && !history.contains("old")));
    }

    #[cfg(windows)]
    #[test]
    fn deleting_the_only_copy_does_not_touch_a_history_that_nobody_read() {
        let delete = [("typed", "clipboard history"), ("key", "enter"), ("key", "ctrl+shift+x")];
        let folder = tempfile::tempdir().unwrap();
        let (file, broken) = (folder.path().join("clips").join("history"), folder.path().join("clips").join("history.broken"));
        let (mut first, _) = bbar(folder.path());
        send(&mut first, &[("clip", "text\tA\nold")]);
        assert!(is_kept(folder.path(), |history| history.contains("old")));
        let before = std::fs::read(&file).unwrap();
        let blocked = block(&file);
        let (mut second, _) = bbar(folder.path());
        send(&mut second, &[("clip", "text\tB\nx")]);
        send(&mut second, &delete);
        drop(blocked);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        send(&mut second, &[("clip", "text\tB\nnew")]);
        assert!(is_kept(folder.path(), |history| history.contains("new") && history.contains("old")));

        std::fs::write(&file, b"broken").unwrap();
        let (mut third, _) = bbar(folder.path());
        send(&mut third, &[("clip", "text\tB\nx")]);
        assert!(is_kept(folder.path(), |history| history.contains("x")));
        send(&mut third, &delete);
        assert!(is_kept(folder.path(), str::is_empty) && broken.exists());
    }

    #[test]
    fn a_core_that_stopped_is_replaced_by_one_that_works() {
        let folder = tempfile::tempdir().unwrap();
        let (mut bbar, _) = bbar(folder.path());
        send(&mut bbar, &[("clip", "text\tA\nold")]);
        assert!(is_kept(folder.path(), |history| history.contains("old")));
        // To the window this is the same as a mistake in Blood.
        bbar.update(|s, _| s.core.stop());
        send(&mut bbar, &[("typed", "clipboard history")]);
        assert!(bbar.state.model.is_error && !bbar.state.model.rows.is_empty());
        send(&mut bbar, &[("typed", "clipboard history"), ("key", "enter")]);
        assert_eq!(bbar.state.model.rows[0].title, "old");
    }

    #[test]
    fn a_password_is_copied_for_no_history() {
        let folder = tempfile::tempdir().unwrap();
        let (mut bbar, clipboard) = bbar(folder.path());
        send(&mut bbar, &[("typed", "password 20")]);
        let password = bbar.state.model.rows[0].detail.clone();
        send(&mut bbar, &[("key", "enter")]);
        assert!(password.len() == 20 && clipboard.content() == Some(others::private(ClipboardContent::new(password))));
    }

    #[test]
    fn a_double_click_is_one_click() {
        let folder = tempfile::tempdir().unwrap();
        let (mut bbar, _) = bbar(folder.path());
        // Clearing the history needs a second press.
        send(&mut bbar, &[("clip", "text\tA\nold"), ("typed", "clear clipboard")]);
        for _ in 0..2 {
            bbar.update(|s, tx| s.press("press", 0, tx));
        }
        assert!(bbar.state.model.notice.contains("again"));
    }

    #[test]
    fn the_settings_open_change_and_close() {
        let folder = tempfile::tempdir().unwrap();
        let (mut bbar, _) = bbar(folder.path());
        send(&mut bbar, &[("key", "ctrl+,"), ("set", "change\tvim\t")]);
        let value = |bbar: &Runtime<State>, id: &str| bbar.state.settings.as_ref().unwrap().settings.lines.iter().find(|line| line.id == id).unwrap().value.clone();
        assert_eq!(value(&bbar, "vim"), "On");
        // The keys that open bbar already can be given again, although bbar listens for them.
        send(&mut bbar, &[("set", "record\thotkey\t")]);
        bbar.update(State::on_hotkey);
        assert!(bbar.state.settings.as_ref().unwrap().settings.records.is_empty() && !is_shown());
    }

    #[test]
    fn the_numbers_come_once_ctrl_is_held_and_not_for_a_chord() {
        let folder = tempfile::tempdir().unwrap();
        let (mut bbar, _) = bbar(folder.path());
        bbar.set_modifier_keys(true);
        bbar.frame(0.0);
        let ctrl = |pressed| Key::Modifier { modifier: CTRL[0], pressed };
        let mut after = |keys: &[Key], frames: usize| {
            for key in keys {
                bbar.key(KeyEvent { key: key.clone(), mods: rune::Mods::NONE });
            }
            for _ in 0..frames {
                bbar.frame(0.01);
            }
            bbar.update(|s, tx| _ = s.poll(tx));
            bbar.state.has_numbers
        };
        assert!(!after(&[ctrl(true)], 20) && after(&[], 20) && !after(&[ctrl(false)], 50));
        assert!(!after(&[ctrl(true), Key::Command(',')], 50));
    }
}
