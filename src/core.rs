//! The Blood core. It decides what the window shows, and what happens when the user does something.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The functions of `core/abi.blood`. A slice is a pointer and a length there.
mod ffi {
    unsafe extern "C" {
        pub fn bb_open(folder: *const u8, folder_len: usize, home: *const u8, home_len: usize, money: *const u8, money_len: usize, has_comma: u32, now: u64) -> u64;
        pub fn bb_on(handle: u64, event: *const u8, event_len: usize, text: *const u8, text_len: usize, now: u64, out: *mut u8, out_len: usize) -> u64;
        pub fn bb_effects(handle: u64, out: *mut u8, out_len: usize) -> u64;
        pub fn bb_model(handle: u64, out: *mut u8, out_len: usize) -> u64;
        pub fn bb_settings(handle: u64, out: *mut u8, out_len: usize) -> u64;
        pub fn bb_marked(handle: u64, title: *const u8, title_len: usize, out: *mut u8, out_len: usize) -> u64;
        pub fn bb_save(file: *const u8, file_len: usize, text: *const u8, text_len: usize) -> u32;
        pub fn bb_close(handle: u64);
        pub fn bb_typist_open() -> u64;
        pub fn bb_typist_learn(handle: u64, text: *const u8, text_len: usize);
        pub fn bb_typist_key(handle: u64, key: *const u8, key_len: usize, out: *mut u8, out_len: usize) -> u64;
    }
}

/// One line of the list. `core/bar.blood` explains the fields.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Row {
    pub section: String,
    pub kind: String,
    pub icon: String,
    pub id: String,
    pub title: String,
    pub detail: String,
    pub left: String,
    pub right: String,
    /// Its short name or its hotkey.
    pub tag: String,
}

/// What stands beside the list for the chosen row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Preview {
    /// `text`, or `image` with the name of its file.
    pub kind: String,
    pub body: String,
    pub facts: Vec<(String, String)>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Action {
    pub title: String,
    pub icon: String,
    pub keys: String,
}

/// Everything there is to draw.
#[derive(Default, Debug)]
pub struct Model {
    pub theme: String,
    pub can_go_back: bool,
    pub selected: usize,
    pub is_panel_open: bool,
    pub selected_action: usize,
    pub is_error: bool,
    /// A line at the bottom of the window.
    pub notice: String,
    /// What the empty search field says.
    pub hint: String,
    /// What Enter does.
    pub main_action: String,
    pub hotkey: String,
    /// Shown at the bottom while letters are not typed.
    pub mode: String,
    /// What stands in place of an empty list.
    pub nothing: String,
    pub rows: Vec<Row>,
    pub actions: Vec<Action>,
    pub preview: Option<Preview>,
}

impl Model {
    pub fn scheme(&self) -> rune::ColorScheme {
        match self.theme.as_str() {
            "dark" => rune::ColorScheme::Dark,
            "light" => rune::ColorScheme::Light,
            _ => rune::ColorScheme::System,
        }
    }
}

/// One line of the settings window. `core/settings.blood` explains the fields.
#[derive(Clone, Default, Debug)]
pub struct Setting {
    pub page: String,
    pub section: String,
    pub kind: String,
    pub id: String,
    pub icon: String,
    pub title: String,
    pub detail: String,
    pub value: String,
    pub choices: String,
    pub file: String,
}

/// Everything there is to draw in the settings window.
#[derive(Default, Debug)]
pub struct Settings {
    /// Where the user is in the first steps, or 0 when they are not there.
    pub step: usize,
    /// Whether they pressed the hotkey there.
    pub has_tried: bool,
    /// The setting that waits for keys.
    pub records: String,
    pub notice: String,
    pub is_error: bool,
    pub hotkey: String,
    pub lines: Vec<Setting>,
}

pub struct Core {
    handle: u64,
    /// Kept between calls, because every list is about as long as the last one.
    buffer: Vec<u8>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Core {
    /// `folder` keeps what the user opened before.
    pub fn open(folder: &Path, money: &str, has_comma: bool) -> Core {
        let home = dirs::home_dir().unwrap_or_default();
        let (folder, home) = (folder.to_string_lossy(), home.to_string_lossy());
        // SAFETY: each pointer and its length belong to one string, which outlives the call.
        let handle = unsafe { ffi::bb_open(folder.as_ptr(), folder.len(), home.as_ptr(), home.len(), money.as_ptr(), money.len(), has_comma.into(), now()) };
        assert_ne!(handle, 0, "the core did not start");
        Core { handle, buffer: vec![0; 1 << 15] }
    }

    /// Reads what `write` has to say, with a larger buffer if this one is too small.
    fn text(&mut self, len: u64, write: unsafe extern "C" fn(u64, *mut u8, usize) -> u64) -> &str {
        let len = len as usize;
        if len > self.buffer.len() {
            self.buffer.resize(len.next_power_of_two(), 0);
            // SAFETY: the buffer has room for as many bytes as it says.
            unsafe { write(self.handle, self.buffer.as_mut_ptr(), self.buffer.len()) };
        }
        std::str::from_utf8(&self.buffer[..len]).unwrap_or_default()
    }

    /// Tells the core about an event, and returns what to do now: a name and its fields each.
    pub fn on(&mut self, event: &str, text: &str) -> Vec<Vec<String>> {
        // SAFETY: as in `open`, and the buffer has room for as many bytes as it says. Blood checks the handle.
        let len = unsafe { ffi::bb_on(self.handle, event.as_ptr(), event.len(), text.as_ptr(), text.len(), now(), self.buffer.as_mut_ptr(), self.buffer.len()) };
        let mut effects: Vec<Vec<String>> = self.text(len, ffi::bb_effects).lines().map(|line| line.split('\t').map(str::to_owned).collect()).collect();
        for text in effects.iter_mut().filter(|effect| matches!(effect[0].as_str(), "put" | "learn" | "keep" | "save")).filter_map(|effect| effect.last_mut()) {
            *text = unescape(text);
        }
        effects
    }

    /// `None` once the core has stopped at a mistake of its own. Blood then answers every call with nothing.
    pub fn model(&mut self) -> Option<Model> {
        // SAFETY: as in `on`.
        let len = unsafe { ffi::bb_model(self.handle, self.buffer.as_mut_ptr(), self.buffer.len()) };
        (len > 0).then(|| parse(self.text(len, ffi::bb_model)))
    }

    pub fn settings(&mut self) -> Settings {
        // SAFETY: as in `on`.
        let len = unsafe { ffi::bb_settings(self.handle, self.buffer.as_mut_ptr(), self.buffer.len()) };
        parse_settings(self.text(len, ffi::bb_settings))
    }

    /// A title with the byte 1 around the letters that were typed, if there are any.
    pub fn marked(&self, title: &str) -> Option<String> {
        // At most every letter has one before and after it.
        let mut marked = vec![0; title.len() * 2 + 2];
        // SAFETY: as in `on`.
        let len = unsafe { ffi::bb_marked(self.handle, title.as_ptr(), title.len(), marked.as_mut_ptr(), marked.len()) } as usize;
        marked.truncate(len);
        String::from_utf8(marked).ok().filter(|marked| !marked.is_empty())
    }
}

/// Writes a file as the core wants it, which can take a second. Returns whether that worked.
pub fn save(file: &str, text: &str) -> bool {
    // SAFETY: as in `Core::open`, and the call uses no handle.
    unsafe { ffi::bb_save(file.as_ptr(), file.len(), text.as_ptr(), text.len()) == 1 }
}

#[cfg(test)]
impl Core {
    pub fn stop(&mut self) {
        // SAFETY: Blood checks the handle in every call.
        unsafe { ffi::bb_close(self.handle) };
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // SAFETY: nobody uses the handle after this.
        unsafe { ffi::bb_close(self.handle) };
    }
}

/// Reads what `Session.model` in `core/session.blood` writes.
fn parse(text: &str) -> Model {
    let mut lines = text.lines();
    let mut head = lines.next().unwrap_or_default().split('\t').map(str::to_owned);
    let mut next = || head.next().unwrap_or_default();
    let mut model = Model {
        selected: next().parse().unwrap_or(0),
        is_panel_open: next() == "1",
        selected_action: next().parse().unwrap_or(0),
        is_error: next() == "1",
        notice: next(),
        hint: next(),
        main_action: next(),
        hotkey: next(),
        mode: next(),
        nothing: next(),
        can_go_back: next() == "1",
        ..Model::default()
    };
    for line in lines {
        let mut fields = line.split('\t').map(str::to_owned);
        let kind = fields.next();
        let mut next = || fields.next().unwrap_or_default();
        match kind.as_deref() {
            Some("theme") => model.theme = next(),
            Some("row") => {
                model.rows.push(Row { section: next(), kind: next(), icon: next(), id: next(), title: next(), detail: next(), left: next(), right: next(), tag: next() });
            }
            Some("preview") => model.preview = Some(Preview { kind: next(), body: unescape(&next()).replace('\r', ""), facts: Vec::new() }),
            Some("fact") => {
                if let Some(preview) = &mut model.preview {
                    preview.facts.push((next(), unescape(&next())));
                }
            }
            Some("action") => model.actions.push(Action { title: next(), icon: next(), keys: next() }),
            _ => {}
        }
    }
    model
}

/// Reads what `Session.settings_model` in `core/settings.blood` writes.
fn parse_settings(text: &str) -> Settings {
    let mut lines = text.lines();
    let mut head = lines.next().unwrap_or_default().split('\t').map(str::to_owned);
    let mut next = || head.next().unwrap_or_default();
    Settings {
        step: next().parse().unwrap_or(0),
        has_tried: next() == "1",
        records: next(),
        notice: next(),
        is_error: next() == "1",
        hotkey: next(),
        lines: lines
            .map(|line| {
                let mut fields = line.split('\t').map(str::to_owned);
                let mut next = || fields.next().unwrap_or_default();
                Setting { page: next(), section: next(), kind: next(), id: next(), icon: next(), title: next(), detail: next(), value: next(), choices: next(), file: next() }
            })
            .collect(),
    }
}

/// Undoes `escape` in `core/text.blood`.
pub fn unescape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        plain.push(match letter {
            '\\' => match letters.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                other => other.unwrap_or('\\'),
            },
            _ => letter,
        });
    }
    plain
}

/// The part of the core that follows the keyboard. It stays on the thread that opened it.
pub struct Typist {
    handle: u64,
    buffer: Vec<u8>,
}

impl Typist {
    pub fn open() -> Typist {
        // SAFETY: the call takes nothing.
        Typist { handle: unsafe { ffi::bb_typist_open() }, buffer: Vec::new() }
    }

    pub fn learn(&mut self, snippets: &str) {
        // An expansion is a number of up to 3 digits, a tab and one of these texts, where a date takes more room than `{date}`.
        self.buffer.resize(snippets.len() * 2 + 8, 0);
        // SAFETY: the pointer and its length belong to one string, which outlives the call.
        unsafe { ffi::bb_typist_learn(self.handle, snippets.as_ptr(), snippets.len()) };
    }

    /// Takes in a letter, `\u{8}`, or nothing for whatever moves the caret. Returns how many letters have to go, and what comes there.
    pub fn key(&mut self, key: &str) -> Option<(usize, String)> {
        // SAFETY: as above, and the buffer has room for as many bytes as it says.
        let len = unsafe { ffi::bb_typist_key(self.handle, key.as_ptr(), key.len(), self.buffer.as_mut_ptr(), self.buffer.len()) } as usize;
        let (letters, text) = std::str::from_utf8(self.buffer.get(..len)?).ok()?.split_once('\t')?;
        Some((letters.parse().ok()?, text.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_crosses_the_border_whole() {
        let folder = tempfile::tempdir().unwrap();
        let mut core = Core::open(folder.path(), "EUR", false);
        // More than the first buffer holds.
        let apps: String = (0..2000).map(|i| format!("id{i}\tMüller {i}\tC:\\{i}.exe\n")).collect();
        core.on("apps", &apps);
        assert_eq!(core.model().unwrap().rows.iter().filter(|row| row.kind == "app").count(), 2000);
        assert_eq!(core.on("typed", "müller 1999"), [vec!["scroll"], vec!["find", "müller 1999"]]);
        let model = core.model().unwrap();
        assert_eq!((model.rows[0].id.as_str(), model.main_action.as_str()), ("id1999", "Open Application"));
        core.on("key", "ctrl+k");
        let model = core.model().unwrap();
        assert!(model.is_panel_open && model.actions.iter().any(|action| action.keys == "ctrl+shift+c"));
    }

    #[test]
    fn an_effect_longer_than_the_buffer_arrives_whole() {
        let folder = tempfile::tempdir().unwrap();
        let mut core = Core::open(folder.path(), "EUR", false);
        let long = "x".repeat(100_000);
        assert_eq!(core.on("typed", &long)[1], ["find".to_owned(), long]);
    }

    #[test]
    fn what_was_opened_is_there_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            let mut core = Core::open(folder.path(), "EUR", false);
            core.on("apps", "a\tAlpha\t\nb\tBeta\t\n");
            core.on("typed", "beta");
            let effects = core.on("key", "enter");
            assert_eq!(effects[2], ["run", "open", "shell:AppsFolder\\b", "Beta"]);
            assert!(effects[3][0] == "save" && save(&effects[3][1], &effects[3][2]));
        }
        let mut core = Core::open(folder.path(), "EUR", false);
        core.on("apps", "a\tAlpha\t\nb\tBeta\t\n");
        assert_eq!((core.model().unwrap().rows[0].section.as_str(), core.model().unwrap().rows[0].id.as_str()), ("Suggestions", "b"));
    }

    #[test]
    fn a_preview_and_a_snippet_keep_their_lines() {
        let folder = tempfile::tempdir().unwrap();
        let mut core = Core::open(folder.path(), "EUR", false);
        assert_eq!(core.on("clip", "text\tEditor\na\\n\tb\nc")[0][0], "keep");
        core.on("typed", "clipboard history");
        core.on("key", "enter");
        assert_eq!(core.model().unwrap().preview.unwrap().body, "a\\n\tb\nc");
        let mut typist = Typist::open();
        typist.learn("mail\ta\\nb\n");
        let typed: Vec<_> = "\"mail ".chars().map(|letter| typist.key(&letter.to_string())).collect();
        assert_eq!(typed.last().unwrap(), &Some((5, "a\nb".to_owned())));
        assert_eq!(typist.key("x"), None);
        typist.learn(&format!("d\t{}\n", "{date}".repeat(50)));
        let typed: Vec<_> = "\"d ".chars().map(|letter| typist.key(&letter.to_string())).collect();
        assert!(matches!(typed.last().unwrap(), Some((2, dates)) if dates.len() == 500 && dates.starts_with("20")));
    }

    /// Presses the keys that open a view of bbar's own.
    fn view(core: &mut Core, name: &str) {
        core.on("typed", name);
        core.on("key", "enter");
    }

    #[test]
    fn a_text_of_any_length_crosses_whole_in_both_directions() {
        let folder = tempfile::tempdir().unwrap();
        let mut core = Core::open(folder.path(), "EUR", false);
        let mut typist = Typist::open();
        // Around the size of the first buffer, and the most that the history takes.
        for len in [1, 2, 100, 32_766, 32_767, 32_768, 32_769, 65_536, 200_000] {
            for letter in ["x", "ä", "😀", "\\", "\n"] {
                let text = format!("<{}>", letter.repeat((len / letter.len()).saturating_sub(2)));
                let line = text.replace('\\', r"\\").replace('\n', r"\n");
                assert!(matches!(&core.on("clip", &format!("text\tEditor\n{text}"))[..], [keep] if keep[0] == "keep" && keep[1].lines().next().unwrap().ends_with(&format!("\t{line}"))));
                view(&mut core, "clipboard history");
                assert!(text.starts_with(&core.model().unwrap().preview.unwrap().body));
                let put = core.on("key", "ctrl+enter").pop().unwrap();
                assert_eq!(put[..3], ["put", "copy", "text"]);
                assert!(put.last() == Some(&text), "{len} bytes of {letter:?}");
                core.on("hidden", "");

                typist.learn(&format!("a\t{line}\n"));
                typist.key("\"");
                typist.key("a");
                assert!(typist.key(" ") == Some((2, text)), "{len} bytes of {letter:?}");
            }
        }
    }
}
