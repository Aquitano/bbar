//! Native app shortcuts and workspace restoration for macOS.
//!
//! This replaces the former companion app with a small, self-contained event
//! router. Configuration is owned by bbar and is migrated once from the old
//! companion's JSON file when the new file does not exist.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc::{self, Receiver, Sender, RecvTimeoutError, TryRecvError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use core_foundation::base::TCFType;
use core_foundation::mach_port::{CFMachPort, CFMachPortRef};
use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
use core_graphics::event::{
    CGEventFlags, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    EventField,
};
use core_graphics::sys::CGEventRef;
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use serde_json::{Map, Value};

use crate::letters::{self, Held};
use crate::{desktop, others};

const RIGHT_COMMAND: u16 = 0x36;
const RIGHT_OPTION: u16 = 0x3D;
const RIGHT_SHIFT: u16 = 0x3C;
const CAPS_LOCK: u16 = 0x39;
const KEY_EQUAL: u16 = 0x18;
const KEY_MINUS: u16 = 0x1B;
const CONFIG_FILE: &str = "workspace.json";
const LEGACY_CONFIG: &str = ".config/starboard/config.json";

/// Keeps the event tap alive for as long as bbar runs.
pub struct Watcher {
    stop: Sender<()>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Config {
    assignments: BTreeMap<char, String>,
    stages: Vec<Stage>,
    launch_if_not_running: bool,
    mouse_follows_focus: bool,
    stage_leader: StageLeader,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stage {
    letter: char,
    name: String,
    apps: Vec<StageApp>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StageApp {
    app: String,
    open: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StageLeader {
    #[default]
    CapsLock,
    RightShift,
    Off,
}

impl Config {
    fn load() -> Self {
        let path = config_path();
        let value = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes).ok(),
            Err(_) => migrate_legacy(&path),
        };
        value.map(Self::from_value).unwrap_or_default()
    }

    fn from_value(value: Value) -> Self {
        let object = value.as_object();
        let mut assignments = BTreeMap::new();
        if let Some(values) = object
            .and_then(|object| object.get("assignments"))
            .and_then(Value::as_object)
        {
            for (letter, app) in values {
                if let (Some(letter), Some(app)) = (single_letter(letter), app.as_str()) {
                    assignments.insert(letter, app.to_owned());
                }
            }
        }
        let stages = object
            .and_then(|object| object.get("stages"))
            .and_then(Value::as_array)
            .map(|stages| {
                stages
                    .iter()
                    .filter_map(|stage| {
                        let object = stage.as_object()?;
                        let letter = single_letter(object.get("letter")?.as_str()?)?;
                        let name = object
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let apps = object
                            .get("apps")
                            .and_then(Value::as_array)
                            .map(|apps| {
                                apps.iter()
                                    .filter_map(|member| {
                                        let member = member.as_object()?;
                                        let app = member.get("app")?.as_str()?.to_owned();
                                        let open = member
                                            .get("open")
                                            .and_then(Value::as_array)
                                            .map(|items| {
                                                items
                                                    .iter()
                                                    .filter_map(Value::as_str)
                                                    .map(str::to_owned)
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        Some(StageApp { app, open })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        Some(Stage { letter, name, apps })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let launch_if_not_running = object
            .and_then(|object| object.get("launchIfNotRunning"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mouse_follows_focus = object
            .and_then(|object| object.get("mouseFollowsFocus"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let stage_leader = match object
            .and_then(|object| object.get("stagesLeader"))
            .and_then(Value::as_str)
        {
            Some("rightShift") => StageLeader::RightShift,
            Some("off") => StageLeader::Off,
            _ => StageLeader::CapsLock,
        };
        Self {
            assignments,
            stages,
            launch_if_not_running,
            mouse_follows_focus,
            stage_leader,
        }
    }

    fn value(&self) -> Value {
        let assignments = self
            .assignments
            .iter()
            .map(|(letter, app)| (letter.to_string(), Value::String(app.clone())))
            .collect::<Map<_, _>>();
        let stages = self
            .stages
            .iter()
            .map(|stage| {
                let apps = stage
                    .apps
                    .iter()
                    .map(|member| {
                        let mut item = Map::new();
                        item.insert("app".to_owned(), Value::String(member.app.clone()));
                        item.insert(
                            "open".to_owned(),
                            Value::Array(member.open.iter().cloned().map(Value::String).collect()),
                        );
                        Value::Object(item)
                    })
                    .collect();
                let mut item = Map::new();
                item.insert("letter".to_owned(), Value::String(stage.letter.to_string()));
                item.insert("name".to_owned(), Value::String(stage.name.clone()));
                item.insert("apps".to_owned(), Value::Array(apps));
                Value::Object(item)
            })
            .collect();
        let mut value = Map::new();
        value.insert("assignments".to_owned(), Value::Object(assignments));
        value.insert(
            "launchIfNotRunning".to_owned(),
            Value::Bool(self.launch_if_not_running),
        );
        value.insert(
            "mouseFollowsFocus".to_owned(),
            Value::Bool(self.mouse_follows_focus),
        );
        value.insert(
            "repeatPress".to_owned(),
            Value::String("cycleWindows".to_owned()),
        );
        value.insert(
            "stagesLeader".to_owned(),
            Value::String(
                match self.stage_leader {
                    StageLeader::CapsLock => "capsLock",
                    StageLeader::RightShift => "rightShift",
                    StageLeader::Off => "off",
                }
                .to_owned(),
            ),
        );
        value.insert("stages".to_owned(), Value::Array(stages));
        Value::Object(value)
    }

    fn save(&self) -> Result<(), String> {
        let path = config_path();
        let Some(parent) = path.parent() else {
            return Err("workspace config has no parent".to_owned());
        };
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let temporary = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(&self.value()).map_err(|error| error.to_string())?;
        std::fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
        std::fs::rename(temporary, path).map_err(|error| error.to_string())?;
        invalidate_snapshot_cache();
        Ok(())
    }

    fn snapshot(&self) -> String {
        let mut output = String::new();
        for (letter, app) in &self.assignments {
            if valid_field(app) {
                output.push_str(&format!("app\t{letter}\t{app}\n"));
            }
        }
        for stage in &self.stages {
            let name = if stage.name.is_empty() {
                format!("Stage {}", stage.letter.to_ascii_uppercase())
            } else {
                stage.name.clone()
            };
            if valid_field(&name) {
                output.push_str(&format!("stage\t{}\t{name}\n", stage.letter));
            }
        }
        output
    }
}

/// A safe, tab-separated view consumed by the Blood core.
pub fn snapshot() -> String {
    let path = config_path();
    let stamp = file_stamp(&path);
    if let Some(snapshot) = SNAPSHOT_CACHE.get_or_init(|| Mutex::new(None)).lock().ok().and_then(|cache| {
        cache.as_ref().filter(|cached| cached.path == path && stamp.as_ref() == Some(&cached.stamp)).map(|cached| cached.text.clone())
    }) {
        return snapshot;
    }
    let (config, cacheable) = match read_config(&path) {
        Some(config) => (config, true),
        None => {
            let config = Config::load();
            (config, read_config(&path).is_some())
        }
    };
    let text = config.snapshot();
    if cacheable
        && let Some(stamp) = file_stamp(&path)
        && let Ok(mut cache) = SNAPSHOT_CACHE.get_or_init(|| Mutex::new(None)).lock()
    {
        *cache = Some(CachedSnapshot { path, stamp, text: text.clone() });
    }
    text
}

fn read_config(path: &Path) -> Option<Config> {
    let bytes = std::fs::read(path).ok()?;
    let value = serde_json::from_slice::<Value>(&bytes).ok()?;
    Some(Config::from_value(value))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    len: u64,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = path.metadata().ok()?;
    Some(FileStamp {
        modified: metadata.modified().ok(),
        created: metadata.created().ok(),
        len: metadata.len(),
        #[cfg(unix)]
        device: metadata.dev(),
        #[cfg(unix)]
        inode: metadata.ino(),
    })
}

struct CachedSnapshot {
    path: PathBuf,
    stamp: FileStamp,
    text: String,
}

static SNAPSHOT_CACHE: OnceLock<Mutex<Option<CachedSnapshot>>> = OnceLock::new();

fn invalidate_snapshot_cache() {
    let Some(cache) = SNAPSHOT_CACHE.get() else { return };
    if let Ok(mut cache) = cache.lock() {
        *cache = None;
    }
}

/// Executes an app shortcut or restores a saved workspace.
pub fn activate(kind: &str, letter: &str) -> Result<(), String> {
    let Some(letter) = single_letter(letter) else {
        return Err("workspace key must be a letter".to_owned());
    };
    let config = Config::load();
    match kind {
        "app" => {
            let Some(app) = config.assignments.get(&letter) else {
                return Err("workspace app shortcut not found".to_owned());
            };
            switch_app(app, false, 0, &config);
            Ok(())
        }
        "stage" => {
            if config.stages.iter().any(|stage| stage.letter == letter) {
                restore_stage(letter, config);
                Ok(())
            } else {
                Err("workspace stage not found".to_owned())
            }
        }
        _ => Err("unknown workspace action".to_owned()),
    }
}

fn single_letter(value: &str) -> Option<char> {
    let mut chars = value.chars();
    let letter = chars.next()?.to_ascii_lowercase();
    (chars.next().is_none() && letter.is_ascii_lowercase()).then_some(letter)
}

fn valid_field(value: &str) -> bool {
    !value.is_empty() && !value.contains(['\t', '\n', '\r'])
}

fn config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("BBAR_WORKSPACE_CONFIG") {
        return PathBuf::from(path);
    }
    dirs::config_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".config"))
        .join("bbar")
        .join(CONFIG_FILE)
}

fn migrate_legacy(path: &Path) -> Option<Value> {
    let home = dirs::home_dir()?;
    let legacy = home.join(LEGACY_CONFIG);
    let bytes = std::fs::read(legacy).ok()?;
    let value = serde_json::from_slice::<Value>(&bytes).ok()?;
    let config = Config::from_value(value.clone());
    let _ = config.save();
    let _ = path;
    Some(value)
}

/// Starts the Right Command app router. The listener is inert until a valid
/// assignment is pressed, so ordinary Command shortcuts continue untouched.
pub fn start() -> Option<Watcher> {
    let (stop, wake) = mpsc::channel();
    std::thread::Builder::new()
        .name("bbar-workspaces".to_owned())
        .spawn(move || watch(wake))
        .ok()?;
    Some(Watcher { stop })
}

fn watch(stop: Receiver<()>) {
    // The user can give the permission at any time, and macOS makes no tap without it.
    while !others::is_trusted(false) {
        if !matches!(stop.recv_timeout(Duration::from_secs(1)), Err(RecvTimeoutError::Timeout)) {
            return;
        }
    }
    let config = Config::load();
    let state = Box::new(TapState::new(
        config,
        config_path()
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok(),
    ));
    let state = Box::into_raw(state);
    let mask = [
        CGEventType::KeyDown,
        CGEventType::KeyUp,
        CGEventType::FlagsChanged,
    ]
    .into_iter()
    .fold(0_u64, |mask, kind| mask | (1_u64 << kind as u32));
    let tap = unsafe {
        CGEventTapCreate(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            mask,
            event_callback,
            state.cast(),
        )
    };
    if tap.is_null() {
        unsafe {
            drop(Box::from_raw(state));
        }
        return;
    }
    let port = unsafe { CFMachPort::wrap_under_create_rule(tap) };
    let Some(source) = port.create_runloop_source(0).ok() else {
        unsafe {
            drop(Box::from_raw(state));
        }
        return;
    };
    let runloop = CFRunLoop::get_current();
    runloop.add_source(&source, unsafe { kCFRunLoopDefaultMode });
    unsafe {
        CGEventTapEnable(port.as_concrete_TypeRef(), true);
    }
    loop {
        CFRunLoop::run_in_mode(
            unsafe { kCFRunLoopDefaultMode },
            Duration::from_millis(100),
            false,
        );
        unsafe {
            (&mut *state).refresh_config();
        }
        unsafe {
            CGEventTapEnable(port.as_concrete_TypeRef(), true);
        }
        match stop.try_recv() {
            Ok(()) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }
    }
    runloop.remove_source(&source, unsafe { kCFRunLoopDefaultMode });
    unsafe {
        drop(Box::from_raw(state));
    }
}

struct TapState {
    config: Config,
    right_command: bool,
    physical_hold: bool,
    stage_armed_until: Option<Instant>,
    consumed: HashSet<u16>,
    active_letter: Option<char>,
    active_stage: Option<char>,
    leader_down: bool,
    cycle_index: HashMap<char, usize>,
    config_mtime: Option<SystemTime>,
}

impl TapState {
    fn new(config: Config, config_mtime: Option<SystemTime>) -> Self {
        Self {
            config,
            right_command: false,
            physical_hold: false,
            stage_armed_until: None,
            consumed: HashSet::new(),
            active_letter: None,
            active_stage: None,
            leader_down: false,
            cycle_index: HashMap::new(),
            config_mtime,
        }
    }

    fn refresh_config(&mut self) {
        let modified = config_path()
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok();
        if modified != self.config_mtime {
            self.config = Config::load();
            self.config_mtime = config_path()
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok();
        }
    }

    fn handle(
        &mut self,
        kind: CGEventType,
        key: u16,
        flags: CGEventFlags,
        autorepeat: bool,
    ) -> bool {
        let held = letters::key();
        let down = letters::modifiers(
            flags.contains(CGEventFlags::CGEventFlagControl),
            flags.contains(CGEventFlags::CGEventFlagAlternate),
            flags.contains(CGEventFlags::CGEventFlagShift),
            flags.contains(CGEventFlags::CGEventFlagCommand),
        );
        let mut pin = down & letters::SHIFT != 0;
        let active = match held {
            Held::Modifiers(required) => {
                pin &= required & letters::SHIFT == 0;
                let active = letters::matches_set(required, down);
                letters::held(active);
                active
            }
            Held::Key(code) => {
                if code == key && matches!(kind, CGEventType::KeyDown | CGEventType::KeyUp) {
                    if !letters::is_on() { return false; }
                    let pressed = matches!(kind, CGEventType::KeyDown);
                    // Session state omits suppressed keys. A remapper may have no hardware key at all.
                    if pressed && !autorepeat {
                        self.physical_hold = unsafe { CGEventSourceKeyState(1, code) };
                    }
                    if letters::held(pressed) == Some(false) {
                        others::press(key, flags, "");
                    }
                    return true;
                }
                // A release can be lost when the event tap is disabled.
                if self.physical_hold && letters::is_held() && !unsafe { CGEventSourceKeyState(1, code) } {
                    letters::held(false);
                }
                letters::is_held() && down & !letters::SHIFT == 0
            }
            Held::Main => flags.bits() & 0x10 != 0 && down & (letters::CTRL | letters::ALT) == 0,
            Held::Alt => flags.bits() & 0x40 != 0 && down & (letters::CTRL | letters::LOGO) == 0,
        };
        match kind {
            CGEventType::FlagsChanged if key == RIGHT_COMMAND => {
                let down = flags.bits() & 0x10 != 0;
                self.right_command = down;
                if letters::key() == Held::Main {
                    letters::held(down);
                }
                if !down {
                    self.active_letter = None;
                    self.cycle_index.clear();
                }
                // Leave the modifier itself visible. If the next key is not
                // assigned, the ordinary Right Command shortcut must still
                // reach the frontmost application unchanged.
                false
            }
            CGEventType::FlagsChanged if key == RIGHT_OPTION && letters::key() == Held::Alt => {
                letters::held(flags.bits() & 0x40 != 0);
                false
            }
            CGEventType::FlagsChanged
                if (key == CAPS_LOCK && self.config.stage_leader == StageLeader::CapsLock)
                    || (key == RIGHT_SHIFT
                        && self.config.stage_leader == StageLeader::RightShift) =>
            {
                let active = !self.config.assignments.is_empty() || !self.config.stages.is_empty();
                if !active {
                    self.leader_down = false;
                    self.stage_armed_until = None;
                    return false;
                }
                let down = if key == CAPS_LOCK {
                    flags.contains(CGEventFlags::CGEventFlagAlphaShift)
                } else {
                    flags.contains(CGEventFlags::CGEventFlagShift)
                };
                if down {
                    self.stage_armed_until = Some(Instant::now() + Duration::from_secs(3));
                    self.leader_down = true;
                    true
                } else if self.leader_down {
                    self.leader_down = false;
                    true
                } else {
                    false
                }
            }
            CGEventType::KeyUp if self.consumed.remove(&key) => true,
            CGEventType::KeyDown => {
                // A shortcut that the user set by hand wins over an automatic letter.
                if active && !autorepeat && letters::is_on()
                    && let Some(letter) = letter_for_key(key)
                    && !(self.right_command && self.config.assignments.contains_key(&letter))
                {
                    letters::press(letter, pin);
                    self.consumed.insert(key);
                    return true;
                }
                if !autorepeat && key != CAPS_LOCK { letters::other(); }
                self.key_down(key, autorepeat)
            }
            _ => false,
        }
    }

    fn key_down(&mut self, key: u16, autorepeat: bool) -> bool {
        if autorepeat && self.consumed.contains(&key) {
            return true;
        }
        if self.right_command {
            let Some(letter) = letter_for_key(key) else {
                return false;
            };
            let Some(app) = self.config.assignments.get(&letter).cloned() else {
                return false;
            };
            if autorepeat {
                self.consumed.insert(key);
                return true;
            }
            let repeated = self.active_letter == Some(letter);
            self.active_letter = Some(letter);
            let index = self.cycle_index.entry(letter).or_default();
            if repeated {
                *index += 1;
            } else {
                *index = 0;
            }
            let cycle_index = *index;
            let config = self.config.clone();
            std::thread::spawn(move || switch_app(&app, repeated, cycle_index, &config));
            self.consumed.insert(key);
            return true;
        }
        if let Some(deadline) = self.stage_armed_until {
            if deadline <= Instant::now() {
                self.stage_armed_until = None;
                return false;
            }
            self.stage_armed_until = None;
            match key {
                KEY_EQUAL => {
                    self.consumed.insert(key);
                    if autorepeat {
                        return true;
                    }
                    let config = self.config.clone();
                    std::thread::spawn(move || save_stage(config));
                    return true;
                }
                KEY_MINUS => {
                    self.consumed.insert(key);
                    let config = self.config.clone();
                    let active = self.active_stage;
                    self.active_stage = None;
                    if autorepeat {
                        return true;
                    }
                    std::thread::spawn(move || close_active_stage(active, config));
                    return true;
                }
                _ => {
                    let Some(letter) = letter_for_key(key) else {
                        return false;
                    };
                    if self
                        .config
                        .stages
                        .iter()
                        .any(|stage| stage.letter == letter)
                    {
                        self.consumed.insert(key);
                        if autorepeat {
                            return true;
                        }
                        self.active_stage = Some(letter);
                        let config = self.config.clone();
                        std::thread::spawn(move || restore_stage(letter, config));
                        return true;
                    }
                }
            }
        }
        false
    }
}

unsafe extern "C" fn event_callback(
    _proxy: *const c_void,
    kind: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        letters::held(false);
        return event;
    }
    if event.is_null() || user_info.is_null() {
        return event;
    }
    // Remappers inject too. Only skip the events sent by bbar itself.
    if unsafe { CGEventGetIntegerValueField(event, EventField::EVENT_SOURCE_USER_DATA) } == others::OURS {
        return event;
    }
    let state = unsafe { &mut *(user_info.cast::<TapState>()) };
    let flags = unsafe { CGEventGetFlags(event) };
    let key =
        unsafe { CGEventGetIntegerValueField(event, EventField::KEYBOARD_EVENT_KEYCODE) as u16 };
    let autorepeat =
        unsafe { CGEventGetIntegerValueField(event, EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0 };
    if state.handle(kind, key, flags, autorepeat) {
        ptr::null_mut()
    } else {
        event
    }
}

fn switch_app(app: &str, repeated: bool, index: usize, config: &Config) {
    let target = desktop::target_of(app);
    let target = target.as_deref();
    let windows = target.and_then(windows_for).unwrap_or_default();
    if !windows.is_empty() {
        let at = if repeated { index % windows.len() } else { 0 };
        others::switch(&windows[at]);
        if config.mouse_follows_focus {
            others::warp_to_window(&windows[at]);
        }
    } else if config.launch_if_not_running {
        let _ = target.map(desktop::open).unwrap_or_else(|| open_named(app));
    }
}

fn windows_for(target: &Path) -> Option<Vec<String>> {
    let target = target.to_string_lossy();
    let mut windows = Vec::new();
    for line in others::list().lines() {
        let parts: Vec<_> = line.split('\t').collect();
        if parts.len() != 4 {
            continue;
        }
        let path = Path::new(parts[3]);
        let target_path = Path::new(target.as_ref());
        let same_app = path == target_path
            || desktop::app_around(parts[3]).is_some_and(|app| app == target_path);
        if same_app {
            windows.push(parts[0].to_owned());
        }
    }
    Some(windows)
}

fn open_named(app: &str) -> Result<(), String> {
    // Shortcuts accept either a display name or a bundle identifier.
    let (flag, value) = if app.contains('.') && !app.contains('/') {
        ("-b", app)
    } else {
        ("-a", app)
    };
    let status = std::process::Command::new("/usr/bin/open")
        .args([flag, value])
        .status()
        .map_err(|error| error.to_string())?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("could not open {app}"))
}

fn restore_stage(letter: char, config: Config) {
    let Some(stage) = config.stages.iter().find(|stage| stage.letter == letter) else {
        return;
    };
    for member in &stage.apps {
        let result = desktop::target_of(&member.app)
            .map(|path| desktop::open(&path))
            .unwrap_or_else(|| open_named(&member.app));
        if result.is_err() {
            continue;
        }
        for item in &member.open {
            let item = expand_home(item);
            let _ = std::process::Command::new("/usr/bin/open")
                .arg(item)
                .status();
        }
    }
    hide_unlisted_apps(stage);
}

fn hide_unlisted_apps(stage: &Stage) {
    let keep: HashSet<_> = stage
        .apps
        .iter()
        .map(|member| member.app.to_ascii_lowercase())
        .collect();
    for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
            continue;
        }
        let name = app
            .localizedName()
            .map(|name| name.to_string().to_ascii_lowercase());
        let bundle = app
            .bundleIdentifier()
            .map(|bundle| bundle.to_string().to_ascii_lowercase());
        let path = app
            .bundleURL()
            .and_then(|url| url.path())
            .map(|path| path.to_string().to_ascii_lowercase());
        if !keep_contains(&keep, name.as_deref())
            && !keep_contains(&keep, bundle.as_deref())
            && !keep_contains(&keep, path.as_deref())
        {
            let _ = app.hide();
        }
    }
}

fn keep_contains(keep: &HashSet<String>, value: Option<&str>) -> bool {
    value.is_some_and(|value| keep.contains(&value.to_ascii_lowercase()))
}

fn close_active_stage(active: Option<char>, config: Config) {
    let Some(active) = active else { return };
    let Some(stage) = config
        .stages
        .into_iter()
        .find(|stage| stage.letter == active)
    else {
        return;
    };
    let targets: Vec<_> = stage
        .apps
        .iter()
        .filter_map(|member| desktop::target_of(&member.app))
        .collect();
    if targets.len() != stage.apps.len() {
        return;
    }
    for line in others::list().lines() {
        let parts: Vec<_> = line.split('\t').collect();
        if parts.len() != 4 {
            continue;
        }
        if targets.iter().any(|target| {
            Path::new(parts[3]) == *target
                || desktop::app_around(parts[3]).is_some_and(|app| app == target)
        }) {
            let _ = others::close(parts[0]);
        }
    }
}

fn save_stage(mut config: Config) {
    let mut seen = HashSet::new();
    let apps = others::list()
        .lines()
        .filter_map(|line| {
            let parts: Vec<_> = line.split('\t').collect();
            if parts.len() != 4 {
                return None;
            }
            let app = desktop::app_around(parts[3])
                .unwrap_or_else(|| Path::new(parts[3]))
                .to_string_lossy()
                .into_owned();
            if !seen.insert(app.clone()) {
                return None;
            }
            Some(StageApp {
                app,
                open: Vec::new(),
            })
        })
        .collect::<Vec<_>>();
    if apps.is_empty() {
        return;
    }
    let letter = ('a'..='z')
        .find(|letter| !config.stages.iter().any(|stage| stage.letter == *letter))
        .unwrap_or('a');
    config.stages.push(Stage {
        letter,
        name: "Saved Workspace".to_owned(),
        apps,
    });
    let _ = config.save();
}

fn expand_home(path: &str) -> String {
    path.strip_prefix("~/").map_or_else(
        || path.to_owned(),
        |tail| {
            dirs::home_dir()
                .unwrap_or_default()
                .join(tail)
                .to_string_lossy()
                .into_owned()
        },
    )
}

fn letter_for_key(key: u16) -> Option<char> {
    // ANSI US keycodes. This matches the physical letter keys used by the
    // former app and keeps the hot path allocation-free.
    const KEYS: &[(u16, char)] = &[
        (0x00, 'a'),
        (0x0B, 'b'),
        (0x08, 'c'),
        (0x02, 'd'),
        (0x0E, 'e'),
        (0x03, 'f'),
        (0x05, 'g'),
        (0x04, 'h'),
        (0x22, 'i'),
        (0x26, 'j'),
        (0x28, 'k'),
        (0x25, 'l'),
        (0x2E, 'm'),
        (0x2D, 'n'),
        (0x1F, 'o'),
        (0x23, 'p'),
        (0x0C, 'q'),
        (0x0F, 'r'),
        (0x01, 's'),
        (0x11, 't'),
        (0x20, 'u'),
        (0x09, 'v'),
        (0x0D, 'w'),
        (0x07, 'x'),
        (0x10, 'y'),
        (0x06, 'z'),
    ];
    KEYS.iter()
        .find_map(|(code, letter)| (*code == key).then_some(*letter))
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: CGEventTapLocation,
        place: CGEventTapPlacement,
        options: CGEventTapOptions,
        events_of_interest: u64,
        callback: unsafe extern "C" fn(
            *const c_void,
            CGEventType,
            CGEventRef,
            *mut c_void,
        ) -> CGEventRef,
        user_info: *const c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventGetFlags(event: CGEventRef) -> CGEventFlags;
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycodes_cover_all_letters() {
        assert_eq!(letter_for_key(0x00), Some('a'));
        assert_eq!(letter_for_key(0x06), Some('z'));
        assert_eq!(letter_for_key(0x35), None);
    }

    #[test]
    fn config_round_trips_assignments_and_stages() {
        let mut config = Config::default();
        config.assignments.insert('c', "Google Chrome".to_owned());
        config.stages.push(Stage {
            letter: 'w',
            name: "Writing".to_owned(),
            apps: vec![StageApp {
                app: "Ghostty".to_owned(),
                open: vec!["~/notes".to_owned()],
            }],
        });
        let round_trip = Config::from_value(config.value());
        assert_eq!(round_trip.assignments, config.assignments);
        assert_eq!(
            round_trip.stages[0].apps[0].open,
            vec!["~/notes".to_owned()]
        );
    }

    #[test]
    fn snapshot_is_sorted_and_safe_for_the_core() {
        let mut config = Config::default();
        config.assignments.insert('g', "Ghostty".to_owned());
        config.assignments.insert('c', "Google Chrome".to_owned());
        let snapshot = config.snapshot();
        assert_eq!(snapshot.lines().next(), Some("app\tc\tGoogle Chrome"));
        assert!(snapshot.lines().all(|line| !line.contains(['\r', '\n'])));
    }

    #[test]
    fn saved_bundle_paths_keep_the_running_app() {
        let keep = HashSet::from(["/applications/google chrome.app".to_owned()]);
        assert!(keep_contains(
            &keep,
            Some("/Applications/Google Chrome.app")
        ));
        assert!(!keep_contains(&keep, Some("/Applications/Ghostty.app")));
    }

    #[test]
    fn generated_configs_round_trip_through_json() {
        for seed in 0..512_u64 {
            let mut config = Config {
                launch_if_not_running: seed % 2 == 0,
                mouse_follows_focus: seed % 3 == 0,
                stage_leader: match seed % 3 {
                    0 => StageLeader::CapsLock,
                    1 => StageLeader::RightShift,
                    _ => StageLeader::Off,
                },
                ..Config::default()
            };
            for offset in 0..(seed % 8) {
                let letter = (b'a' + offset as u8) as char;
                config.assignments.insert(
                    letter,
                    generated_text(seed.wrapping_add(offset), (seed % 12) as usize),
                );
            }
            for offset in 0..(seed % 5) {
                let apps = (0..(seed % 4))
                    .map(|app| StageApp {
                        app: generated_text(seed + app + offset, (app % 10) as usize),
                        open: (0..(app % 3))
                            .map(|item| generated_text(seed + item + app, (item % 9) as usize))
                            .collect(),
                    })
                    .collect();
                config.stages.push(Stage {
                    letter: (b'a' + offset as u8) as char,
                    name: generated_text(seed + offset, (seed % 14) as usize),
                    apps,
                });
            }
            assert_eq!(Config::from_value(config.value()), config, "seed {seed}");
        }
    }

    #[test]
    fn generated_snapshot_rows_never_contain_control_separators() {
        for seed in 0..512_u64 {
            let mut config = Config::default();
            config.assignments.insert(
                'a',
                generated_text(seed, (seed % 24) as usize),
            );
            config.stages.push(Stage {
                letter: 'b',
                name: generated_text(seed.wrapping_mul(3), (seed % 24) as usize),
                ..Stage::default()
            });
            for line in config.snapshot().lines() {
                assert_eq!(line.split('\t').count(), 3, "seed {seed}");
                assert!(!line.contains(['\r', '\n']), "seed {seed}");
            }
        }
    }

    fn generated_text(mut seed: u64, length: usize) -> String {
        const ALPHABET: &[u8] = b"abCD09 _-./\t\r\n";
        let mut output = String::with_capacity(length);
        for _ in 0..length {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            output.push(ALPHABET[(seed >> 32) as usize % ALPHABET.len()] as char);
        }
        output
    }

    #[test]
    fn leader_only_arms_with_configured_actions() {
        let mut state = TapState::new(Config::default(), None);
        assert!(!state.handle(
            CGEventType::FlagsChanged,
            CAPS_LOCK,
            CGEventFlags::CGEventFlagAlphaShift,
            false,
        ));

        let mut config = Config::default();
        config.assignments.insert('a', "App".to_owned());
        let mut state = TapState::new(config, None);
        assert!(state.handle(
            CGEventType::FlagsChanged,
            CAPS_LOCK,
            CGEventFlags::CGEventFlagAlphaShift,
            false,
        ));
        assert!(state.stage_armed_until.is_some());
    }

    #[test]
    fn right_shift_leader_consumes_release() {
        let mut config = Config {
            stage_leader: StageLeader::RightShift,
            ..Config::default()
        };
        config.stages.push(Stage {
            letter: 'a',
            ..Stage::default()
        });
        let mut state = TapState::new(config, None);
        assert!(state.handle(
            CGEventType::FlagsChanged,
            RIGHT_SHIFT,
            CGEventFlags::CGEventFlagShift,
            false,
        ));
        assert!(state.handle(
            CGEventType::FlagsChanged,
            RIGHT_SHIFT,
            CGEventFlags::default(),
            false
        ));
    }

    #[test]
    fn stage_action_repeats_are_consumed_without_running_again() {
        let mut config = Config::default();
        config.stages.push(Stage {
            letter: 'a',
            ..Stage::default()
        });
        let mut state = TapState::new(config, None);
        let _ = state.handle(
            CGEventType::FlagsChanged,
            CAPS_LOCK,
            CGEventFlags::CGEventFlagAlphaShift,
            false,
        );
        assert!(state.handle(
            CGEventType::KeyDown,
            KEY_EQUAL,
            CGEventFlags::default(),
            false
        ));
        assert!(state.handle(
            CGEventType::KeyDown,
            KEY_EQUAL,
            CGEventFlags::default(),
            true
        ));
        assert!(state.handle(
            CGEventType::KeyUp,
            KEY_EQUAL,
            CGEventFlags::default(),
            false
        ));
    }
}
