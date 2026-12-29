//! What the user copied, encrypted so that only their own account can read it.

use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

#[cfg(target_os = "macos")]
use crate::keychain::{crypt, has_key};
use rune::ClipboardImage;
#[cfg(windows)]
use windows::Win32::Foundation::{HLOCAL, LocalFree};
#[cfg(windows)]
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

/// A day more than the core keeps anything that is not pinned.
const LONGEST_KEPT: Duration = Duration::from_secs(8 * 86400);
/// The file with all texts. The images have names of 16 digits beside it.
const HISTORY: &str = "history";
/// A history that is broken for good. It goes when it is as old as the images may get.
const BROKEN: &str = "history.broken";

/// What Windows says about a file that another program keeps for itself.
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;

pub enum Job {
    /// The whole history as the core writes it.
    Keep(String),
    /// The user wants nothing of it to stay, whatever is on the disk.
    Forget,
    /// What to do once the file is there comes last.
    Image(String, ClipboardImage, Box<dyn FnOnce() + Send>),
    /// An image that nobody needs anymore.
    Drop(String),
}

/// Why a file that is there cannot be read.
enum Unread {
    /// Only for now, because another program is using it or the Keychain is locked.
    Blocked,
    /// Damaged, or closed to this user.
    Broken,
}

pub struct Vault {
    folder: PathBuf,
    jobs: Sender<Job>,
    /// The history on the disk is one that nobody has read yet, so nothing may replace it.
    is_unread: bool,
}

impl Vault {
    pub fn open(folder: &Path) -> Vault {
        let folder = folder.join("clips");
        // Without the folder the history ends with this program.
        let _ = std::fs::create_dir_all(&folder);
        let (jobs, work) = mpsc::channel();
        let place = folder.clone();
        std::thread::spawn(move || {
            // Only the newest of several histories matters.
            let mut history = None;
            let mut is_forgotten = false;
            loop {
                // What the user wanted gone has to go, even if another program is using the file now.
                let next = if is_forgotten { work.recv_timeout(Duration::from_secs(1)) } else { work.recv().map_err(RecvTimeoutError::from) };
                if matches!(next, Err(RecvTimeoutError::Disconnected)) {
                    return;
                }
                for job in next.into_iter().chain(work.try_iter()) {
                    match job {
                        Job::Keep(text) => history = Some(text),
                        Job::Forget => (history, is_forgotten) = (None, true),
                        Job::Image(name, image, is_there) => {
                            // Even if it is there, because its age counts from the last copy.
                            if write(&place.join(name), image.png()) {
                                is_there();
                            }
                        }
                        Job::Drop(name) => _ = std::fs::remove_file(place.join(name)),
                    }
                }
                // Clearing must work even when the Keychain cannot encrypt a replacement.
                if is_forgotten {
                    is_forgotten = [HISTORY, BROKEN].into_iter().any(|name| {
                        std::fs::remove_file(place.join(name)).is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound)
                    });
                }
                if !is_forgotten && let Some(text) = history.take() {
                    write(&place.join(HISTORY), text.as_bytes());
                }
            }
        });
        Vault { folder, jobs, is_unread: false }
    }

    /// Writes in the background, one after the other.
    pub fn send(&self, job: Job) {
        // The thread only ends with this program.
        let _ = self.jobs.send(job);
    }

    /// The history on the disk. It is also empty when it cannot be read, and then `keep` tries again.
    pub fn history(&mut self) -> String {
        let history = self.read_history();
        self.is_unread = history.is_err();
        // Only a history that can be read says which images are pinned.
        if let Ok(history) = &history {
            forget_old(&self.folder, history);
        }
        history.unwrap_or_default()
    }

    fn read_history(&self) -> Result<String, Unread> {
        let bytes = read(&self.folder.join(HISTORY))?.unwrap_or_default();
        String::from_utf8(bytes).map_err(|_| Unread::Broken)
    }

    /// Writes the history in the background. If the one on the disk can only be read now, it returns that instead,
    /// and has to be called again with both together.
    pub fn keep(&mut self, text: String) -> Option<String> {
        if self.is_unread {
            match self.read_history() {
                Ok(old) => {
                    self.is_unread = false;
                    return Some(old);
                }
                // The next copy tries again. Until then the new ones are only in the memory.
                Err(Unread::Blocked) => return None,
                Err(Unread::Broken) => std::fs::rename(self.folder.join(HISTORY), self.folder.join(BROKEN)).ok()?,
            }
        }
        self.is_unread = false;
        self.send(Job::Keep(text));
        None
    }

    /// Empties the history, also one that nobody could read.
    pub fn forget(&mut self) {
        self.is_unread = false;
        self.send(Job::Forget);
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }
}

/// Deletes what the history does not know anymore, for example after a crash.
fn forget_old(folder: &Path, history: &str) {
    // The text of an image is its name, a space and its size.
    let images: Vec<&str> = history.lines().filter(|line| line.starts_with("image\t")).filter_map(|line| line.split('\t').nth(3)?.split(' ').next()).collect();
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name == HISTORY || images.contains(&name.as_str()) {
            continue;
        }
        let age = file.metadata().and_then(|about| about.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > LONGEST_KEPT) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// The image in a file of the vault.
pub fn image(file: &Path) -> Option<ClipboardImage> {
    ClipboardImage::from_png(read(file).ok()??)
}

/// The same image gets the same name, so that it is there once.
pub fn name(image: &ClipboardImage) -> String {
    let mut hash = DefaultHasher::new();
    image.png().hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// The image of a file, small enough for the space beside the list: width, height and RGBA.
pub fn preview(file: &Path) -> Option<(u32, u32, Vec<u8>)> {
    /// Twice the space, for displays that draw with 200 %.
    const MOST: u32 = 900;
    // On a Mac Rune only reads images of up to 1024 pixels, and most screenshots are larger.
    #[cfg(target_os = "macos")]
    return crate::desktop::picture(image(file)?.png(), MOST);
    #[cfg(windows)]
    return shrink(&image(file)?, MOST);
}

#[cfg(windows)]
fn shrink(image: &ClipboardImage, most: u32) -> Option<(u32, u32, Vec<u8>)> {
    let image = image.to_rgba()?;
    let (width, height) = image.dimensions();
    let by = width.max(height).div_ceil(most);
    if by <= 1 {
        return Some((width, height, image.into_raw()));
    }
    // Each new pixel is the average of a square.
    let (small_width, small_height) = (width / by, height / by);
    let pixels = image.as_raw();
    let mut small = Vec::with_capacity((small_width * small_height * 4) as usize);
    for y in 0..small_height {
        for x in 0..small_width {
            let mut sum = [0u32; 4];
            for row in y * by..(y + 1) * by {
                let start = ((row * width + x * by) * 4) as usize;
                for pixel in pixels[start..start + (by * 4) as usize].as_chunks::<4>().0 {
                    for (sum, part) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(*part);
                    }
                }
            }
            small.extend(sum.map(|sum| (sum / (by * by)) as u8));
        }
    }
    Some((small_width.max(1), small_height.max(1), small)).filter(|(width, height, pixels)| pixels.len() == (width * height * 4) as usize)
}

/// The old file stays whole until the new one is, even if the power goes. Returns whether that worked.
fn write(file: &Path, bytes: &[u8]) -> bool {
    let next = file.with_extension("new");
    let done = crypt(bytes, true).is_some_and(|secret| {
        let written = File::create(&next).and_then(|mut new| new.write_all(&secret).and_then(|()| new.sync_all()));
        written.and_then(|()| std::fs::rename(&next, file)).is_ok()
    });
    if !done {
        // Then this part of the history ends with this program, which is no reason to bother anyone.
        let _ = std::fs::remove_file(&next);
    }
    done
}

/// What is in a file, or nothing when there is none.
fn read(file: &Path) -> Result<Option<Vec<u8>>, Unread> {
    match std::fs::read(file) {
        // Without the key nobody can say whether the file is damaged.
        Ok(bytes) => crypt(&bytes, false).map(Some).ok_or(if has_key() { Unread::Broken } else { Unread::Blocked }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) if matches!(error.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION)) => Err(Unread::Blocked),
        Err(_) => Err(Unread::Broken),
    }
}

/// Windows gives out its key for as long as the user is logged in.
#[cfg(windows)]
fn has_key() -> bool {
    true
}

/// Encrypts or decrypts with the key that Windows keeps for this user.
#[cfg(windows)]
fn crypt(bytes: &[u8], is_new: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: bytes.len().try_into().ok()?, pbData: bytes.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `from` describes `bytes`, which neither call changes, and `to` takes memory that is freed below.
    unsafe {
        if is_new {
            CryptProtectData(&raw const from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &raw mut to).ok()?;
        } else {
            CryptUnprotectData(&raw const from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &raw mut to).ok()?;
        }
        let result = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData.cast())));
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn clearing_unread_history_removes_the_file() {
        use crate::keychain::IS_LOCKED;
        let folder = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(folder.path());
        let file = vault.file(HISTORY);
        assert!(write(&file, b"old"));
        IS_LOCKED.set(true);
        assert!(vault.history().is_empty());
        vault.forget();
        assert!((0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            !file.exists()
        }));
        IS_LOCKED.set(false);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_locked_keychain_does_not_cost_the_history() {
        use crate::keychain::IS_LOCKED;
        let folder = tempfile::tempdir().unwrap();
        drop(Vault::open(folder.path()));
        let (file, broken) = (folder.path().join("clips").join(HISTORY), folder.path().join("clips").join(BROKEN));
        assert!(write(&file, b"old"));
        let before = std::fs::read(&file).unwrap();
        IS_LOCKED.set(true);
        let mut vault = Vault::open(folder.path());
        assert!(vault.history().is_empty() && vault.keep("new".to_owned()).is_none());
        assert!(std::fs::read(&file).unwrap() == before && !broken.exists());
        IS_LOCKED.set(false);
        assert_eq!(vault.keep("new".to_owned()).as_deref(), Some("old"));
    }

    fn content(file: &Path) -> Vec<u8> {
        read(file).ok().flatten().unwrap()
    }

    #[test]
    fn what_is_written_is_secret_and_comes_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a");
        assert!(write(&file, b"my text"));
        assert!(!std::fs::read(&file).unwrap().windows(7).any(|part| part == b"my text"));
        assert_eq!(content(&file), b"my text");
        std::fs::write(&file, b"broken").unwrap();
        assert!(matches!(read(&file), Err(Unread::Broken)));
    }

    /// The same numbers in every run, so that a failure comes back.
    fn bytes(seed: u64, len: usize) -> Vec<u8> {
        let mut state = seed;
        std::iter::repeat_with(|| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 56) as u8
        })
        .take(len)
        .collect()
    }

    #[test]
    fn any_bytes_come_back_and_a_damaged_file_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a");
        // An empty history has to replace the old one, or what was cleared is back after a restart.
        for (seed, len) in [1, 0, 2, 15, 16, 17, 4095, 4096, 100_000, 4_000_000].into_iter().enumerate() {
            let plain = bytes(seed as u64, len);
            assert!(write(&file, &plain) && content(&file) == plain, "{len} bytes");
        }
        assert!(write(&file, &bytes(1, 100)));
        let secret = std::fs::read(&file).unwrap();
        for at in 0..secret.len() {
            let mut damaged = secret.clone();
            damaged[at] ^= 1 << (at % 8);
            // Some bytes of the header mean nothing to Windows.
            assert!(crypt(&damaged, false).is_none_or(|plain| plain == bytes(1, 100)), "byte {at}");
            assert!(crypt(&secret[..at], false).is_none(), "cut at {at}");
        }
    }

    #[test]
    fn only_old_files_that_the_history_does_not_know_are_forgotten() {
        const PINNED: &str = "text\tA\t1\told one\tpinned\nimage\tA\t1\tpicture 8 × 6\tpinned\n";
        let folder = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(folder.path());
        let [history, picture, old, new] = [HISTORY, "picture", "old", "new"].map(|name| vault.file(name));
        assert!(write(&history, PINNED.as_bytes()) && write(&picture, b"a") && write(&old, b"b") && write(&new, b"c"));
        let past = std::time::SystemTime::now() - LONGEST_KEPT - Duration::from_secs(60);
        for file in [&history, &picture, &old] {
            std::fs::File::options().write(true).open(file).unwrap().set_modified(past).unwrap();
        }
        assert_eq!(vault.history(), PINNED);
        assert!(history.exists() && picture.exists() && !old.exists() && new.exists());
        std::fs::write(&history, b"broken").unwrap();
        assert_eq!(vault.history(), "");
        assert!(picture.exists());
    }
}
