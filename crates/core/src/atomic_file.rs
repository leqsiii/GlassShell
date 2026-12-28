//! Replacing a file in one step, and reading one that may be too large.
//! The old content stays until the new one is complete on the disk.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// An antivirus or the search indexer holds a file only for a moment.
const REPLACE_ATTEMPTS: u32 = 5;
const REPLACE_PAUSE: Duration = Duration::from_millis(30);

/// Writes `bytes` to a new file next to `dest`, then puts it in the place of `dest`.
/// On any error `dest` keeps its old content: it is never opened for writing.
pub fn replace_file(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    let _turn = Turn::wait(dest);

    if let Some(dir) = dest.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut name = dest
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?
        .to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = dest.with_file_name(name);

    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let mut attempt = 1;
        loop {
            match fs::rename(&tmp, dest) {
                Err(e) if attempt < REPLACE_ATTEMPTS && is_held(&e) => {
                    attempt += 1;
                    std::thread::sleep(REPLACE_PAUSE);
                }
                done => return done,
            }
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Another program has the file open: that passes, a full disk or a missing folder does not.
fn is_held(e: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    e.kind() == io::ErrorKind::PermissionDenied
        || matches!(e.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

static WRITING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WRITTEN: Condvar = Condvar::new();

/// Two saves of one file share the name of the new file, so they go one after another.
/// Saves of different files do not wait: a held one takes 120 ms to give up.
struct Turn(PathBuf);

impl Turn {
    fn wait(dest: &Path) -> Self {
        let busy = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut busy = WRITTEN
            .wait_while(busy, |busy| busy.iter().any(|p| p == dest))
            .unwrap_or_else(PoisonError::into_inner);
        busy.push(dest.to_path_buf());
        Self(dest.to_path_buf())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut busy = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        busy.retain(|p| *p != self.0);
        WRITTEN.notify_all();
    }
}

/// Settings take kilobytes. A larger file is not ours, and it is not loaded to find that out.
pub const MAX_SETTINGS_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Reads a file of at most `max` bytes. A larger one is an error, found without loading it all.
pub fn read_limited(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("The file is larger than {max} bytes"),
        ));
    }
    Ok(bytes)
}

/// The text of a settings file, see [`read_limited`].
pub fn read_settings_text(path: &Path) -> io::Result<String> {
    String::from_utf8(read_limited(path, MAX_SETTINGS_FILE_BYTES)?)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "The file is not UTF-8 text"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    const SHARE_READ_WRITE: u32 = 0x1 | 0x2;

    #[test]
    fn a_blocked_replace_keeps_the_old_file_and_leaves_no_other() {
        let dir = std::env::temp_dir().join(format!("glass_replace_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("a.toml");
        replace_file(&path, b"old").unwrap();

        // Others may write to the file but not replace it: the old code then overwrote it.
        let held = fs::File::options()
            .read(true)
            .share_mode(SHARE_READ_WRITE)
            .open(&path)
            .unwrap();
        assert!(replace_file(&path, b"new").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        drop(held);
        replace_file(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_held_file_does_not_delay_the_save_of_another() {
        let dir = std::env::temp_dir().join(format!("glass_replace_held_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (held, free) = (dir.join("held.zip"), dir.join("free.toml"));
        replace_file(&held, b"old").unwrap();
        let _turn = Turn::wait(&held);
        let (done, saved) = std::sync::mpsc::channel();
        std::thread::spawn({
            let free = free.clone();
            move || done.send(replace_file(&free, b"new").is_ok())
        });
        // The turn of `held` is never given back here, so a shared lock would wait for ever.
        assert_eq!(saved.recv_timeout(Duration::from_secs(20)), Ok(true));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_over_the_limit_is_refused() {
        let path = std::env::temp_dir().join(format!("glass_limit_{}", std::process::id()));
        fs::write(&path, b"12345").unwrap();
        assert_eq!(read_limited(&path, 5).unwrap(), b"12345");
        assert!(read_limited(&path, 4).is_err());
        // Only the size is large here, the disk holds nothing.
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_SETTINGS_FILE_BYTES + 1).unwrap();
        assert!(read_settings_text(&path).is_err());
        assert_eq!(file.metadata().unwrap().len(), MAX_SETTINGS_FILE_BYTES + 1);
        drop(file);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn saves_at_the_same_time_leave_one_whole_file() {
        let dir = std::env::temp_dir().join(format!("glass_replace_two_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("a.bin");
        std::thread::scope(|s| {
            for byte in [1u8, 2] {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..20 {
                        replace_file(path, &[byte; 4096]).unwrap();
                    }
                });
            }
        });
        let back = fs::read(&path).unwrap();
        assert_eq!(back.len(), 4096);
        assert!(back.iter().all(|b| *b == back[0]));
        fs::remove_dir_all(&dir).unwrap();
    }
}
