//! Elapsed time with the title running, checkpointed beside its settings.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static SESSION: OnceLock<Session> = OnceLock::new();

struct Session {
    path: PathBuf,
    started: Instant,
    // Time from other sessions, so that the menu never waits on a disk write.
    previous: AtomicU64,
    saved: Mutex<u64>,
}

fn read_total(path: &Path) -> io::Result<u64> {
    match fs::read_to_string(path) {
        Ok(text) => text
            .trim()
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid playtime total")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

impl Session {
    fn open(path: PathBuf) -> io::Result<Self> {
        let previous = AtomicU64::new(read_total(&path)?);
        Ok(Self {
            path,
            started: Instant::now(),
            previous,
            saved: Mutex::new(0),
        })
    }

    fn save(&self, elapsed: u64) -> io::Result<()> {
        let mut saved = self.saved.lock().unwrap_or_else(|e| e.into_inner());
        if elapsed <= *saved {
            return Ok(());
        }
        // Keep concurrent launches from replacing each other's increments. A separate
        // lock file keeps its identity when the total is atomically replaced.
        let _lock = lock_total(&self.path)?;
        let total = read_total(&self.path)?.saturating_add(elapsed - *saved);
        let temp = self.path.with_extension("tmp");
        let mut file = File::create(&temp)?;
        writeln!(file, "{total}")?;
        file.sync_all()?;
        drop(file);
        fs::rename(temp, &self.path)?;
        self.previous
            .store(total.saturating_sub(elapsed), Ordering::Relaxed);
        *saved = elapsed;
        Ok(())
    }
}

fn lock_total(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LockFileEx};
        // SAFETY: a synchronous file, offset zero and a live OVERLAPPED. Closing
        // the file releases this byte-range lock, including on process termination.
        let ok = unsafe {
            LockFileEx(
                file.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK,
                0,
                1,
                0,
                &mut std::mem::zeroed(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(file)
}

/// Track a successfully spawned title. The runner already waits for this thread;
/// a timed wait lets it checkpoint without a worker or work on a frame/input path.
#[cfg(windows)]
pub fn track<T>(main: &std::thread::JoinHandle<T>, path: PathBuf) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};

    match Session::open(path) {
        Ok(session) => {
            let _ = SESSION.set(session);
        }
        Err(e) => {
            tracing::warn!("playtime unavailable: {e}");
            return;
        }
    }
    // SAFETY: the caller owns the join handle for this whole wait.
    while unsafe { WaitForSingleObject(main.as_raw_handle(), 60_000) } == WAIT_TIMEOUT {
        checkpoint();
    }
    checkpoint();
}

/// The title may exit the process directly without returning to the runner.
#[cfg(windows)]
pub(crate) fn checkpoint() {
    if let Some(s) = SESSION.get()
        && let Err(e) = s.save(s.started.elapsed().as_secs())
    {
        tracing::warn!("playtime not saved: {e}");
    }
}

pub(crate) fn minutes(now: Instant) -> Option<(u64, u64)> {
    let s = SESSION.get()?;
    let elapsed = now.saturating_duration_since(s.started).as_secs();
    Some((
        elapsed / 60,
        s.previous.load(Ordering::Relaxed).saturating_add(elapsed) / 60,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn concurrent_writers_keep_both_sessions() {
        let dir =
            std::env::temp_dir().join(format!("larp-playtime-overlap-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("playtime.txt");
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for elapsed in [65, 37] {
                let session = Session::open(path.clone()).unwrap();
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    session.save(elapsed).unwrap();
                });
            }
        });
        assert_eq!(read_total(&path).unwrap(), 102);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checkpoints_survive_restart_and_merge_only_unsaved_seconds() {
        let dir = std::env::temp_dir().join(format!("larp-playtime-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("playtime.txt");
        let first = Session::open(path.clone()).unwrap();
        let overlap = Session::open(path.clone()).unwrap();
        first.save(60).unwrap();
        overlap.save(21).unwrap();
        first.save(60).unwrap();
        first.save(83).unwrap();
        assert_eq!(read_total(&path).unwrap(), 104);
        assert_eq!(first.previous.load(Ordering::Relaxed), 21);
        // A crash leaves an unfinished temporary file. Only the committed total counts.
        fs::write(path.with_extension("tmp"), "999").unwrap();
        let next = Session::open(path.clone()).unwrap();
        assert_eq!(next.previous.load(Ordering::Relaxed), 104);
        fs::write(&path, "broken").unwrap();
        assert!(next.save(10).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
        fs::write(&path, "104\n").unwrap();
        next.save(12).unwrap();
        assert_eq!(read_total(&path).unwrap(), 116);
        fs::remove_dir_all(dir).unwrap();
    }
}
