//! Files come from blood-tree, which follows every change on the drives while it runs.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use blood_tree_engine::autostart;
use blood_tree_engine::index::pipe;
use blood_tree_engine::index::{Order, Request, SortBy, default_file};
use blood_tree_engine::scan::Flags;

/// What the Blood core shows a line for that starts blood-tree.
const IS_OFF: &str = "?";
/// The core picks the best of these. The newest are asked for, because a short query fits thousands.
const MOST: usize = 300;

/// The paths with a name that fits, one on each line, where folders end with a separator.
pub fn find(query: &str) -> String {
    let order = Order { by: SortBy::Modified, is_descending: true };
    match pipe::ask(&Request { query: query.to_owned(), order, limit: MOST }) {
        Some(Ok(answer)) => {
            let mut list = String::new();
            for row in answer.rows.iter().filter(|row| !row.path.contains(['\t', '\n'])) {
                list.push_str(row.path.trim_end_matches('\\'));
                list.push_str(if row.flags().has(Flags::DIR) { "\\\n" } else { "\n" });
            }
            list
        }
        // Half a word of its syntax is a mistake to blood-tree, and only means nothing yet here.
        Some(Err(_)) => String::new(),
        None if program().is_some() => IS_OFF.to_owned(),
        None => String::new(),
    }
}

/// blood-tree beside this program, or else on the `PATH`.
fn program() -> Option<PathBuf> {
    let name = "blood-tree.exe";
    let beside = std::env::current_exe().ok()?.with_file_name(name);
    let on_path = || std::env::split_paths(&std::env::var_os("PATH")?).map(|folder| folder.join(name)).find(|file| file.is_file());
    if beside.is_file() { Some(beside) } else { on_path() }
}

/// Starts blood-tree in the tray, or its window when it still has to ask how to read the drives.
pub fn start() -> Result<(), String> {
    let has_index = default_file().is_some_and(|file| file.exists());
    run(has_index.then_some(OsStr::new("--background")))
}

/// Starts blood-tree in the tray if nobody else does. A second one would open the window of the first, and one without an
/// index has to ask something, which can wait until somebody looks for a file.
pub fn start_unseen() {
    if default_file().is_none_or(|file| !file.exists()) {
        return;
    }
    if autostart::is_on() {
        // Windows may be starting it right now. It does not after an update, or if the user turned that off in Task Manager.
        std::thread::sleep(Duration::from_secs(30));
    }
    if !pipe::is_running() {
        _ = start();
    }
}

/// Opens blood-tree's window, to show what uses the space in a folder.
pub fn show(folder: Option<&Path>) -> Result<(), String> {
    run(folder.map(Path::as_os_str))
}

fn run(arg: Option<&OsStr>) -> Result<(), String> {
    let program = program().ok_or("blood-tree.exe is not beside bbar")?;
    // blood-tree is made with Rune, too, and decides for itself what draws it.
    Command::new(program).args(arg).env_remove(crate::DRAWS_ON).spawn().map(drop).map_err(|error| error.to_string())
}
