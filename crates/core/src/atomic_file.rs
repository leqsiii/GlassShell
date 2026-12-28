//! Replacing a file in one step. The old content stays until the new one is complete on the disk.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// An antivirus or the search indexer holds a file only for a moment.
const REPLACE_ATTEMPTS: u32 = 5;
const REPLACE_PAUSE: Duration = Duration::from_millis(30);

/// Writes `bytes` to a new file next to `dest`, then puts it in the place of `dest`.
/// On any error `dest` keeps its old content: it is never opened for writing.
pub fn replace_file(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    // Two saves of one file share the name of the new file.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);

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
                Err(_) if attempt < REPLACE_ATTEMPTS => {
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
