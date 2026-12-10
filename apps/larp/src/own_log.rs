//! `logs\play.log` for a run started without a launcher.
//!
//! The launchers (`bin\launch.ps1`, started by `series-x.cmd` and
//! `series-s.cmd`) send the run's standard output and standard error to the
//! package's `logs\play.log`. When `larp.exe run` is started by itself, as
//! Steam starts a non-Steam game, both go to a console window and no file
//! keeps them, so `zip-logs` finds no log of the run, or an earlier run's.
//!
//! Such a run sends both to that same file itself, from before the log's
//! first line: every line a launcher would have kept, in the order written.
//! The console says where the log went, as the launcher does. A run started
//! with no standard handles at all (detached from any console) keeps its log
//! the same way: nothing else would.

use std::path::{Path, PathBuf};

/// Where a standard stream goes, as far as keeping the log is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// A console window: the lines are shown, and gone when it closes.
    Console,
    /// No handle at all: the lines go nowhere.
    Missing,
    /// A file or a pipe: a launcher or the user keeps the lines.
    Elsewhere,
}

/// Where a run started from the package's `bin` folder keeps its log:
/// `<package>\logs\play.log`, the launchers' file. `None` when standard
/// output or standard error is already sent to a file or a pipe (a
/// launcher's file, a redirect the user asked for), or when the executable
/// is not in a folder named `bin` (a build tree, a copy).
pub fn path(stdout: Stream, stderr: Stream, exe: &Path) -> Option<PathBuf> {
    if stdout == Stream::Elsewhere || stderr == Stream::Elsewhere {
        return None;
    }
    let bin = exe.parent()?;
    if !bin.file_name()?.to_str()?.eq_ignore_ascii_case("bin") {
        return None;
    }
    Some(bin.parent()?.join("logs").join("play.log"))
}

/// Sends standard output and standard error to `logs\play.log` when
/// [`path`] gives one, replacing an earlier file there as the launchers do.
/// If the file cannot be made or the handles cannot be changed, the log
/// stays where it was.
#[cfg(windows)]
pub fn keep() {
    use std::io::IsTerminal;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let stdout = stream(STD_OUTPUT_HANDLE, std::io::stdout().is_terminal());
    let stderr = stream(STD_ERROR_HANDLE, std::io::stderr().is_terminal());
    let Some(log) = path(stdout, stderr, &exe) else {
        return;
    };
    match create(&log) {
        Ok(file) => {
            eprintln!("log:  {}", log.display());
            if let Err(e) = redirect(file) {
                eprintln!("log:  {} not kept ({e}); the log stays in this window", log.display());
            }
        }
        Err(e) => eprintln!("log:  {} not written ({e}); the log stays in this window", log.display()),
    }
}

#[cfg(not(windows))]
pub fn keep() {}

/// Where the standard stream `id` goes: `is_terminal` is what Rust's
/// `IsTerminal` says of it, false both for a file or pipe and for no handle.
#[cfg(windows)]
fn stream(id: u32, is_terminal: bool) -> Stream {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::GetStdHandle;
    // SAFETY: reads the process's handle table entry; no pointers.
    let handle = unsafe { GetStdHandle(id) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        Stream::Missing
    } else if is_terminal {
        Stream::Console
    } else {
        Stream::Elsewhere
    }
}

/// Which standard stream [`point_both`] changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Out,
    Err,
}

/// What [`point_both`] left the two streams pointing at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pointed {
    /// Both go to the new handle.
    Both,
    /// Neither: both are as they were.
    Neither,
    /// Standard output still goes to the new handle (giving it its old one
    /// back failed too), so that handle must stay open.
    OutOnly,
}

/// Points standard output, then standard error, at `to` through `set` (the
/// OS call, `SetStdHandle`). If the second call fails, standard output gets
/// `old_out` back, so the two do not end up split between the file and where
/// they were.
fn point_both<H: Copy>(to: H, old_out: H, mut set: impl FnMut(Which, H) -> bool) -> Pointed {
    if !set(Which::Out, to) {
        return Pointed::Neither;
    }
    if set(Which::Err, to) {
        Pointed::Both
    } else if set(Which::Out, old_out) {
        Pointed::Neither
    } else {
        Pointed::OutOnly
    }
}

fn create(path: &Path) -> std::io::Result<std::fs::File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        // zip-logs can read a live log. A second writer falls back to its console.
        file.share_mode(FILE_SHARE_READ);
    }
    file.open(path)
}

/// Makes `file` the process's standard output and standard error, one handle
/// for both so their lines keep their order. Rust's `stdout()` and
/// `stderr()` look the handle up at each write, so every later line, the
/// tracing ones included, goes to the file. The handle stays open for the
/// rest of the process. If either cannot be changed, both are put back as
/// they were and the file is closed (left open only if standard output
/// cannot be given its old handle back).
#[cfg(windows)]
fn redirect(file: std::fs::File) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::windows::io::{FromRawHandle, IntoRawHandle};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    let _ = std::io::stdout().flush();
    // SAFETY: reads the process's handle table entry; no pointers.
    let old_out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    let handle = file.into_raw_handle();
    let mut error = None;
    let pointed = point_both(handle, old_out, |which, to| {
        let id = if which == Which::Out { STD_OUTPUT_HANDLE } else { STD_ERROR_HANDLE };
        // SAFETY: `to` is either the open file handle, which is never closed
        // while it is a standard handle, or the handle standard output had.
        let ok = unsafe { SetStdHandle(id, to) } != 0;
        if !ok && error.is_none() {
            error = Some(std::io::Error::last_os_error());
        }
        ok
    });
    match pointed {
        Pointed::Both => return Ok(()),
        // SAFETY: `handle` came from `into_raw_handle` above and, both
        // standard handles being as they were, nothing else holds it.
        Pointed::Neither => drop(unsafe { std::fs::File::from_raw_handle(handle) }),
        // Standard output still writes to it: it stays open.
        Pointed::OutOnly => {}
    }
    Err(error.unwrap_or_else(std::io::Error::last_os_error))
}

#[cfg(test)]
mod tests {
    use super::Stream::{Console, Elsewhere, Missing};
    use super::{Pointed, Which, create, path, point_both};
    use std::path::Path;

    #[test]
    fn a_run_started_from_bin_in_a_console_keeps_logs_play_log() {
        for exe in [r"D:\Games\Larp\bin\larp.exe", r"D:\Games\Larp\BIN\larp.exe"] {
            assert_eq!(
                path(Console, Console, Path::new(exe)).as_deref(),
                Some(Path::new(r"D:\Games\Larp\logs\play.log")),
                "{exe}"
            );
        }
    }

    #[test]
    fn a_run_with_no_standard_handles_keeps_logs_play_log_too() {
        // Started detached from any console: the lines would go nowhere.
        let exe = Path::new(r"D:\Games\Larp\bin\larp.exe");
        let log = Some(Path::new(r"D:\Games\Larp\logs\play.log"));
        assert_eq!(path(Missing, Missing, exe).as_deref(), log);
        assert_eq!(path(Console, Missing, exe).as_deref(), log);
        assert_eq!(path(Missing, Console, exe).as_deref(), log);
    }

    #[test]
    fn a_launcher_or_user_redirect_is_left_alone() {
        let exe = Path::new(r"D:\Games\Larp\bin\larp.exe");
        // The launchers send both to logs\play.log themselves.
        assert_eq!(path(Elsewhere, Elsewhere, exe), None);
        // `larp run ... > out.txt` or `2> err.txt`: the user's choice stands.
        assert_eq!(path(Elsewhere, Console, exe), None);
        assert_eq!(path(Console, Elsewhere, exe), None);
        assert_eq!(path(Elsewhere, Missing, exe), None);
        assert_eq!(path(Missing, Elsewhere, exe), None);
    }

    #[test]
    fn no_log_file_outside_a_package_bin_folder() {
        assert_eq!(path(Console, Console, Path::new(r"D:\src\larp\target\release\larp.exe")), None);
        assert_eq!(path(Console, Console, Path::new("larp.exe")), None);
    }

    /// Runs [`point_both`] with handles as numbers: standard output starts at
    /// 1, standard error at 2, the file is 9; `fail` lists the calls (in
    /// order, from 0) that fail. Gives what it returned and where the two
    /// streams point after it.
    fn point_with(fail: &[usize]) -> (Pointed, u32, u32) {
        let (mut out, mut err, mut call) = (1u32, 2u32, 0usize);
        let pointed = point_both(9u32, 1u32, |which, to| {
            let ok = !fail.contains(&call);
            call += 1;
            if ok {
                *(if which == Which::Out { &mut out } else { &mut err }) = to;
            }
            ok
        });
        (pointed, out, err)
    }

    #[test]
    fn both_streams_go_to_the_file_together_or_neither_does() {
        assert_eq!(point_with(&[]), (Pointed::Both, 9, 9));
        // Standard output refused: nothing changes.
        assert_eq!(point_with(&[0]), (Pointed::Neither, 1, 2));
        // Standard error refused: standard output gets its old handle back,
        // so the two are not split between the file and the console.
        assert_eq!(point_with(&[1]), (Pointed::Neither, 1, 2));
        // Giving it back refused too: the file must stay open.
        assert_eq!(point_with(&[1, 2]), (Pointed::OutOnly, 9, 2));
    }

    #[cfg(windows)]
    #[test]
    fn an_active_play_log_can_be_read_but_cannot_be_truncated() {
        use std::io::Write;

        let root = std::env::temp_dir().join(format!("larp-active-log-{}", std::process::id()));
        let log = root.join("play.log");
        let mut active = create(&log).unwrap();
        active.write_all(b"first line\n").unwrap();
        assert_eq!(std::fs::read(&log).unwrap(), b"first line\n");

        let second_error = create(&log).err().and_then(|err| err.raw_os_error());
        active.write_all(b"last line\n").unwrap();
        drop(active);
        let contents = std::fs::read(&log).unwrap();
        drop(create(&log).unwrap());
        let next_run = std::fs::read(&log).unwrap();
        std::fs::remove_dir_all(root).unwrap();

        assert_eq!(contents, b"first line\nlast line\n");
        assert_eq!(second_error, Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32));
        assert!(next_run.is_empty());
    }

    #[test]
    fn the_log_file_makes_its_folder_and_replaces_an_earlier_run() {
        let root = std::env::temp_dir().join(format!("larp-own-log-{}", std::process::id()));
        let log = root.join("logs").join("play.log");
        let _ = std::fs::remove_dir_all(&root);
        drop(create(&log).unwrap());
        assert!(log.is_file());
        std::fs::write(&log, b"an earlier run").unwrap();
        drop(create(&log).unwrap());
        assert_eq!(std::fs::read(&log).unwrap(), b"");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(all(windows, test))]
#[test]
fn windows_process_keeps_stdout_and_tracing() {
    use std::{env, fs, io::IsTerminal, os::windows::io::AsRawHandle, process::Command};
    use windows_sys::Win32::System::Console::{AllocConsole, FreeConsole, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};

    const PROBE: &str = "own-log-probe.exe";
    const STDOUT: &str = "own-log stdout marker";
    const TRACE: &str = "own-log tracing marker";
    let exe = env::current_exe().unwrap();
    if exe.file_name() == Some(std::ffi::OsStr::new(PROBE)) {
        let console;
        if env::var_os("OWN_LOG_CONSOLE_PROBE").is_some() {
            // SAFETY: the probe detaches only itself before creating its own console.
            unsafe {
                FreeConsole();
                assert_ne!(AllocConsole(), 0);
            }
            console = fs::OpenOptions::new().read(true).write(true).open("CONOUT$").unwrap();
            for stream in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                // SAFETY: the console file stays open through the calls to keep and the writers.
                assert_ne!(unsafe { SetStdHandle(stream, console.as_raw_handle()) }, 0);
            }
            assert!(std::io::stdout().is_terminal() && std::io::stderr().is_terminal());
        }
        keep();
        larp_core::logging::init();
        println!("{STDOUT}");
        tracing::warn!("{TRACE}");
        return;
    }

    struct Package(PathBuf);
    impl Drop for Package {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = env::temp_dir().join(format!("larp-process-log-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let package = Package(root);
    let bin = package.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let probe = bin.join(PROBE);
    fs::copy(exe, &probe).unwrap();
    let log = package.0.join("logs/play.log");
    let mut child = Command::new(probe);
    child.args(["--exact", "own_log::windows_process_keeps_stdout_and_tracing", "--nocapture"]);
    child.env("LARP_LOG", "warn");
    child.env("OWN_LOG_CONSOLE_PROBE", "1");
    let direct = child.output().unwrap();
    assert!(direct.status.success(), "{direct:?}");
    let kept = fs::read_to_string(&log).unwrap();
    assert!(kept.contains(STDOUT) && kept.contains(TRACE), "{kept}");

    // Command::output gives this child separate stdout and stderr pipes.
    child.env_remove("OWN_LOG_CONSOLE_PROBE");
    let redirected = child.output().unwrap();
    assert!(redirected.status.success(), "{redirected:?}");
    assert!(String::from_utf8_lossy(&redirected.stdout).contains(STDOUT));
    assert!(String::from_utf8_lossy(&redirected.stderr).contains(TRACE));
    assert_eq!(fs::read_to_string(log).unwrap(), kept);
}
