//! The programs that run and the ports they listen on.

use std::collections::{BTreeSet, HashMap};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Threading::{
    IsProcessCritical, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};
use windows::core::BOOL;

use crate::others;

/// A process that stays open, so that its number cannot go to another one.
struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: `open` made the handle, and nobody else has it.
        unsafe { _ = CloseHandle(self.0) };
    }
}

impl Process {
    /// `None` for what this user may not stop, and for what Windows cannot run without.
    fn open(number: u32) -> Option<Process> {
        const RIGHTS: PROCESS_ACCESS_RIGHTS = PROCESS_ACCESS_RIGHTS(PROCESS_QUERY_LIMITED_INFORMATION.0 | PROCESS_TERMINATE.0 | PROCESS_SYNCHRONIZE.0);
        if number == std::process::id() {
            return None;
        }
        let mut is_critical = BOOL(1);
        // SAFETY: the handle is closed when `process` goes, and `is_critical` outlives the call.
        unsafe {
            let process = Process(OpenProcess(RIGHTS, false, number).ok()?);
            IsProcessCritical(process.0, &raw mut is_critical).ok()?;
            (!is_critical.as_bool()).then_some(process)
        }
    }

    fn file(&self) -> Option<String> {
        others::file_behind(self.0)
    }

    /// What Task Manager shows as its memory.
    fn bytes(&self) -> usize {
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2 { cb: size, ..Default::default() };
        // SAFETY: `memory` has the size that is passed.
        unsafe { _ = GetProcessMemoryInfo(self.0, (&raw mut memory).cast(), size) };
        memory.PrivateWorkingSetSize
    }

    /// Returns whether it is gone.
    fn stop(&self) -> bool {
        // SAFETY: the handle is open and has both rights.
        unsafe {
            // This also fails for one that has just ended by itself.
            _ = TerminateProcess(self.0, 1);
            WaitForSingleObject(self.0, 1000).0 == 0
        }
    }
}

/// The numbers of all processes and the names of their files.
fn all() -> HashMap<u32, String> {
    let mut found = HashMap::new();
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` has the size that it says, and the snapshot is closed again.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut next = Process32FirstW(snapshot, &raw mut entry);
        while next.is_ok() {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            found.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..len]));
            next = Process32NextW(snapshot, &raw mut entry);
        }
        _ = CloseHandle(snapshot);
    }
    found
}

/// Every port that a program listens on, with the number of its process.
fn ports() -> BTreeSet<(u16, u32)> {
    let four = table(AF_INET.0).into_iter().flat_map(|table| rows(&table, |row: MIB_TCPROW_OWNER_PID| (row.dwLocalPort, row.dwOwningPid)));
    let six = table(AF_INET6.0).into_iter().flat_map(|table| rows(&table, |row: MIB_TCP6ROW_OWNER_PID| (row.dwLocalPort, row.dwOwningPid)));
    // The port stands in network order in the lower half.
    four.chain(six).map(|(port, process)| (u16::from_be(port as u16), process)).collect()
}

/// Windows' table of the programs that listen: how many rows, and then the rows.
fn table(family: u16) -> Option<Vec<u32>> {
    let mut size = 0;
    // The table can grow between two calls.
    for _ in 0..5 {
        let mut table = vec![0u32; (size as usize).div_ceil(4)];
        let into = (size > 0).then(|| table.as_mut_ptr().cast());
        // SAFETY: `table` has room for `size` bytes.
        if unsafe { GetExtendedTcpTable(into, &raw mut size, false, family.into(), TCP_TABLE_OWNER_PID_LISTENER, 0) } == 0 {
            return Some(table);
        }
    }
    None
}

fn rows<T>(table: &[u32], read: impl Fn(T) -> (u32, u32)) -> Vec<(u32, u32)> {
    let Some((&count, rest)) = table.split_first() else { return Vec::new() };
    // SAFETY: both kinds of row are only numbers of four bytes and bytes, and each chunk is as long as one.
    rest.chunks_exact(size_of::<T>() / 4).take(count as usize).map(|row| read(unsafe { row.as_ptr().cast::<T>().read_unaligned() })).collect()
}

/// A line for each process that can be stopped: `program`, its file, its name and its memory. Then one for each port:
/// `port`, its number, the file of its program, which is empty if that cannot be stopped, and the name.
pub fn list() -> String {
    let mut list = String::new();
    let mut files = HashMap::new();
    let all = all();
    for &number in all.keys() {
        let Some(process) = Process::open(number) else { continue };
        let Some(file) = process.file() else { continue };
        list.push_str(&format!("program\t{file}\t{}\t{}\n", others::name(&file), process.bytes()));
        files.insert(number, file);
    }
    let lines: BTreeSet<_> = ports()
        .into_iter()
        .map(|(port, process)| match files.get(&process) {
            Some(file) => (port, file.as_str(), others::name(file)),
            None => (port, "", all.get(&process).cloned().unwrap_or_default()),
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
    let numbers: Vec<u32> = match port.parse::<u16>() {
        Ok(port) => ports().into_iter().filter(|(number, _)| *number == port).map(|(_, process)| process).collect(),
        Err(_) => all().into_keys().collect(),
    };
    // The list may be old, so only the file says that it is still the same program.
    let found: Vec<_> = numbers.into_iter().filter_map(Process::open).filter(|process| process.file().is_some_and(|its| its == file)).collect();
    let left = found.iter().filter(|process| !process.stop()).count();
    if left == 0 { Ok(!found.is_empty()) } else { Err("Windows did not let bbar stop it".to_owned()) }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_port_belongs_to_the_program_that_listens() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(ports().contains(&(port, std::process::id())));
        // This program cannot stop itself.
        assert!(list().lines().any(|line| line.starts_with(&format!("port\t{port}\t\t"))));
    }

    #[test]
    fn only_the_chosen_program_ends() {
        let folder = tempfile::tempdir().unwrap();
        // A copy, so that no program of the user has the same file.
        let start = |name: &str| {
            let file = folder.path().join(name);
            std::fs::copy(r"C:\Windows\System32\PING.EXE", &file).unwrap();
            let child = Command::new(&file).args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
            (file.to_string_lossy().into_owned(), child)
        };
        let ((one, mut first), (two, mut second)) = (start("bbar-one.exe"), start("bbar-two.exe"));
        let is_listed = |file: &str| list().lines().any(|line| line.split('\t').nth(1) == Some(file) && line.split('\t').count() == 4);
        assert!(is_listed(&one) && is_listed(&two));
        assert!(end(&one, "").unwrap());
        assert!(first.try_wait().unwrap().is_some() && !is_listed(&one));
        assert!(second.try_wait().unwrap().is_none());
        // It listens on no port.
        assert!(!end(&two, "1").unwrap());
        assert!(second.try_wait().unwrap().is_none());
        second.kill().unwrap();
        second.wait().unwrap();
    }
}
