//! The programs that run and the ports they listen on.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// A line for each process that can be stopped: `program`, its file, its name and its memory. Then one for each port:
/// `port`, its number, the file of its program, which is empty if that cannot be stopped, and the name.
pub fn list() -> String {
    let mut list = String::new();
    let files: HashMap<i32, String> = all().into_iter().filter_map(|process| Some((process, file_of(process)?))).collect();
    for (&process, file) in &files {
        list.push_str(&format!("program\t{file}\t{}\t{}\n", name(file), memory(process)));
    }
    let lines: BTreeSet<_> = ports()
        .into_iter()
        .map(|(port, process)| match files.get(&process) {
            Some(file) => (port, file.clone(), name(file)),
            None => (port, String::new(), file_of(process).map(|file| name(&file)).unwrap_or_default()),
        })
        .collect();
    for (port, file, name) in lines {
        list.push_str(&format!("port\t{port}\t{file}\t{name}\n"));
    }
    list
}

/// Stops all processes of a program, or only those that listen on a port. What they did not save is lost.
/// Returns whether there was still something to stop.
pub fn end(file: &str, port: &str) -> Result<bool, String> {
    let mut found = all();
    if let Ok(port) = port.parse::<u16>() {
        let ports = ports();
        found.retain(|&process| ports.contains(&(port, process)));
    }
    // The list may be old, so only the file says that it is still the same program.
    found.retain(|&process| file_of(process).is_some_and(|its| its == file));
    let left = found.iter().filter(|&&process| !stop(process)).count();
    if left == 0 { Ok(!found.is_empty()) } else { Err("macOS did not let bbar stop it".to_owned()) }
}

/// Every process that this user may stop, besides bbar.
fn all() -> Vec<i32> {
    // SAFETY: without a buffer the call only counts, and then it gets the size of the buffer.
    let mut all = unsafe {
        let mut all = vec![0; libc::proc_listallpids(std::ptr::null_mut(), 0).max(0) as usize + 16];
        let count = libc::proc_listallpids(all.as_mut_ptr().cast(), size_of_val(all.as_slice()) as i32);
        all.truncate(count.max(0) as usize);
        all
    };
    // SAFETY: signal 0 does nothing, but is refused where the others would be, too.
    all.retain(|&process| process > 1 && process != std::process::id() as i32 && unsafe { libc::kill(process, 0) } == 0);
    all
}

/// The file of a process, or nothing if it has ended.
pub fn file_of(process: i32) -> Option<String> {
    let mut path = [0; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `path` has the size that is passed.
    let len = unsafe { libc::proc_pidpath(process, path.as_mut_ptr().cast(), path.len() as u32) };
    let path = String::from_utf8_lossy(&path[..len.max(0) as usize]).into_owned();
    (!path.is_empty() && !path.contains(['\t', '\n'])).then_some(path)
}

fn memory(process: i32) -> u64 {
    let size = size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: the structure is only numbers, and has the size that is passed.
    unsafe {
        let mut task: libc::proc_taskinfo = std::mem::zeroed();
        libc::proc_pidinfo(process, libc::PROC_PIDTASKINFO, 0, (&raw mut task).cast(), size);
        task.pti_resident_size
    }
}

/// The app that a program belongs to, or else its file.
fn name(file: &str) -> String {
    crate::desktop::app_around(file).unwrap_or(Path::new(file)).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Every port that a program listens on, with the number of its process.
fn ports() -> BTreeSet<(u16, i32)> {
    let Ok(output) = Command::new("/usr/sbin/lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pn"]).output() else { return BTreeSet::new() };
    let (mut process, mut found) = (0, BTreeSet::new());
    // A line `p123` for each process, and below it one like `n127.0.0.1:3000` for each port.
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some(number) = line.strip_prefix('p') {
            process = number.parse().unwrap_or(0);
        } else if let Some(port) = line.strip_prefix('n').and_then(|address| address.rsplit(':').next()?.parse().ok()) {
            found.insert((port, process));
        }
    }
    found
}

/// Asks a process to end, and ends it if it does not. Returns whether it is gone.
fn stop(process: i32) -> bool {
    for (signal, patience) in [(libc::SIGTERM, 1000), (libc::SIGKILL, 200)] {
        // SAFETY: the call takes two numbers.
        unsafe { libc::kill(process, signal) };
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(patience) {
            // One that has ended keeps its number until its parent asks, but it has no file.
            if file_of(process).is_none() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::process::Stdio;

    use super::*;

    #[test]
    fn a_port_belongs_to_the_program_that_listens() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(ports().contains(&(port, std::process::id() as i32)));
        // This program cannot stop itself.
        assert!(list().lines().any(|line| line.starts_with(&format!("port\t{port}\t\t"))));
    }

    #[test]
    fn only_the_chosen_program_ends() {
        let folder = tempfile::tempdir().unwrap();
        // macOS ends copies of its own programs.
        let start = |name: &str| {
            let (source, file) = (folder.path().join("wait.c"), folder.path().join(name));
            std::fs::write(&source, "#include <unistd.h>\nint main(void) { sleep(60); }\n").unwrap();
            assert!(Command::new("cc").arg("-o").args([&file, &source]).status().unwrap().success());
            let child = Command::new(&file).stdout(Stdio::null()).spawn().unwrap();
            // The folder for temporary files is behind a link.
            (std::fs::canonicalize(&file).unwrap().to_string_lossy().into_owned(), child)
        };
        let ((one, mut first), (two, mut second)) = (start("bbar-one"), start("bbar-two"));
        let is_listed = |file: &str| list().lines().any(|line| line.split('\t').nth(1) == Some(file) && line.split('\t').count() == 4);
        assert!(is_listed(&one) && is_listed(&two));
        assert!(end(&one, "").unwrap());
        assert!(first.wait().is_ok() && !is_listed(&one));
        // It listens on no port.
        assert!(!end(&two, "1").unwrap());
        assert!(second.try_wait().unwrap().is_none());
        second.kill().unwrap();
        second.wait().unwrap();
    }
}
