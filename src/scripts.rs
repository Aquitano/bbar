//! Runs the user's own commands.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::desktop;

/// How long the user waits for what a script writes. One that writes nothing for bbar may take as long as it likes.
const PATIENCE: Duration = Duration::from_secs(30);
/// More than anyone copies, and little enough for the memory.
const MOST_WRITTEN: usize = 4 << 20;

/// Runs a file with the program in `runner` and what it needs before the file, or as it is. Returns what it wrote.
pub fn run(file: &Path, runner: &str, is_awaited: bool) -> Result<String, String> {
    run_within(PATIENCE, file, runner, is_awaited)
}

fn run_within(patience: Duration, file: &Path, runner: &str, is_awaited: bool) -> Result<String, String> {
    let mut words = words_of(runner).into_iter();
    let mut command = match words.next() {
        Some(program) => {
            let mut command = Command::new(program);
            command.args(words).arg(file);
            command
        }
        None => Command::new(file),
    };
    if let Some(folder) = file.parent() {
        command.current_dir(folder);
    }
    desktop::prepare(&mut command);
    command.stdin(Stdio::null()).stdout(if is_awaited { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let (written, complaint) = (child.stdout.take().map(collect), child.stderr.take().map(collect));
    let status = if is_awaited { wait(&mut child, patience)? } else { child.wait().map_err(|error| error.to_string())? };
    if status.success() {
        let written = written.map(all_of).unwrap_or_default();
        if written.len() > MOST_WRITTEN {
            return Err(format!("It wrote more than {} MB", MOST_WRITTEN >> 20));
        }
        return Ok(desktop::written(&written).trim_end().to_owned());
    }
    let complaint = desktop::written(&complaint.map(all_of).unwrap_or_default());
    Err(complaint.lines().map(str::trim).find(|line| !line.is_empty()).map_or_else(|| status.to_string(), str::to_owned))
}

/// The program and what comes after it. Quotes hold a path with spaces together.
fn words_of(runner: &str) -> Vec<String> {
    let mut is_quoted = false;
    let words = runner.split(|letter: char| {
        is_quoted ^= letter == '"';
        letter == ' ' && !is_quoted
    });
    words.map(|word| word.replace('"', "")).filter(|word| !word.is_empty()).collect()
}

fn wait(child: &mut Child, patience: Duration) -> Result<std::process::ExitStatus, String> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Ok(status);
        }
        if start.elapsed() > patience {
            // With everything that it started, or that would go on without anyone knowing.
            desktop::end(child.id());
            let _ = child.kill();
            return Err(format!("It took longer than {} seconds", patience.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reads along until the end, because a script stops when nobody takes what it writes. Only a little more than
/// `MOST_WRITTEN` is kept.
fn collect(from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, parts) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut from, mut part, mut kept) = (from, [0; 8192], 0);
        while let Ok(count @ 1..) = from.read(&mut part) {
            if kept <= MOST_WRITTEN {
                kept += count;
                let _ = send.send(part[..count].to_vec());
            }
        }
    });
    parts
}

/// Everything that was written once the script has ended. A program that it left open may hold on to the end of it.
fn all_of(parts: Receiver<Vec<u8>>) -> Vec<u8> {
    let mut all = Vec::new();
    while let Ok(part) = parts.recv_timeout(Duration::from_millis(500)) {
        all.extend(part);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    const POWERSHELL: &str = "powershell -NoProfile -ExecutionPolicy Bypass -File";

    fn try_script(name: &str, text: &str, runner: &str, patience: u64) -> Result<String, String> {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(name);
        std::fs::write(&file, text).unwrap();
        run_within(Duration::from_secs(patience), &file, runner, true)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_script_gives_what_it_wrote_or_says_why_not() {
        assert_eq!(try_script("a b.sh", "echo one\necho two", "/bin/sh", 20).unwrap(), "one\ntwo");
        assert_eq!(try_script("a.sh", "echo not today >&2\nexit 3", "/bin/sh", 20).unwrap_err(), "not today");
        assert!(try_script("a.py", "", "bbar-has-no-such-program", 20).is_err());
        assert!(try_script("a.sh", "head -c 5000000 /dev/zero", "/bin/sh", 20).unwrap_err().contains("more than 4 MB"));
    }

    #[cfg(windows)]
    #[test]
    fn a_script_gives_what_it_wrote_or_says_why_not() {
        assert_eq!(try_script("a b.cmd", "@echo one\r\n@echo two\r\n", "", 20).unwrap(), "one\r\ntwo");
        assert_eq!(try_script("a.ps1", "Write-Output ([char]0xFC)", POWERSHELL, 20).unwrap(), "ü");
        assert_eq!(try_script("a.cmd", "@echo not today 1>&2\r\n@exit /b 3\r\n", "", 20).unwrap_err(), "not today");
        assert!(try_script("a.py", "", "bbar-has-no-such-program", 20).is_err());
        // More than a pipe holds.
        assert!(try_script("a.ps1", "'x' * 200000", POWERSHELL, 20).unwrap().len() == 200_000);
        // It runs to its end even when that is more than bbar keeps.
        assert!(try_script("a.ps1", "'x' * 5MB; exit 0", POWERSHELL, 20).unwrap_err().contains("more than 4 MB"));
    }

    #[test]
    fn a_path_with_spaces_can_run_a_script() {
        assert_eq!(words_of(r#""C:\Program Files\node.exe"  --flag="a b" -x"#), [r"C:\Program Files\node.exe", "--flag=a b", "-x"]);
        assert!(words_of("").is_empty());
    }

    #[test]
    fn a_script_that_takes_too_long_ends_with_all_it_started() {
        let start = Instant::now();
        let (name, text, runner) = if cfg!(windows) { ("a.cmd", "@ping -n 60 127.0.0.1 >nul\r\n", "") } else { ("a.sh", "sleep 60\n", "/bin/sh") };
        assert!(try_script(name, text, runner, 1).unwrap_err().contains("longer than 1 second"));
        assert!(start.elapsed() < Duration::from_secs(15));
    }
}
