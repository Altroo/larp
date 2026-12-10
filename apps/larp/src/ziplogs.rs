//! `larp zip-logs` bundles the latest logs and settings and redacts profile names.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

// Wine's Windows user can differ from the host account. Match the profile
// directory itself, including mixed separators and escaped log paths.
fn sanitize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut copied = 0;
    let sep = ['/', '\\'];
    for (i, _) in input.match_indices(sep) {
        if i < copied {
            continue;
        }
        // Only absolute paths. Leave ordinary asset folders like data/users/ intact.
        if input[..i]
            .ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\'))
        {
            continue;
        }
        if input[i..].starts_with("//")
            && (input[..i].ends_with("http:") || input[..i].ends_with("https:"))
        {
            continue;
        }
        let path = input[i..].trim_start_matches(sep);
        let Some(end) = path.find(sep) else { continue };
        let root = &path[..end];
        if !root.eq_ignore_ascii_case("Users") && !root.eq_ignore_ascii_case("home") {
            continue;
        }
        let rest = path[end..].trim_start_matches(sep);
        let user = rest
            .split(['/', '\\', '"', '\r', '\n', '\t', '\0'])
            .next()
            .unwrap_or_default();
        // Preserve a trailing diagnostic. A space alone can be part of the name.
        let user = user.split_once(": ").map_or(user, |(name, _)| name);
        if user.is_empty() || matches!(user, "." | ".." | "<user>") {
            continue;
        }
        let start = input.len() - rest.len();
        out.push_str(&input[copied..start]);
        out.push_str("<user>");
        copied = start + user.len();
    }
    out.push_str(&input[copied..]);
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Writes a standard uncompressed (Store) ZIP file containing `(name, bytes)` entries.
/// The text of a log or settings file whatever its encoding: UTF-16 by its
/// byte order mark (LE or BE), UTF-8 without its mark, and anything else as
/// UTF-8 with the bytes that are not UTF-8 replaced, so no file is left out of
/// the zip for its encoding. A UTF-16 file cut off after an odd byte ends
/// in U+FFFD for it.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], word: fn([u8; 2]) -> u16| {
        let words = rest.chunks_exact(2).map(|c| word([c[0], c[1]]));
        let mut text: String = char::decode_utf16(words)
            .map(|c| c.unwrap_or('\u{FFFD}'))
            .collect();
        if !rest.len().is_multiple_of(2) {
            text.push('\u{FFFD}');
        }
        text
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Decode and redact a text entry before it enters the archive.
fn text_entry(zip_name: String, path: &Path) -> std::io::Result<(String, Vec<u8>)> {
    let bytes = fs::read(path)?;
    Ok((zip_name, sanitize_text(&decode_text(&bytes)).into_bytes()))
}

fn add_text_file(entries: &mut Vec<(String, Vec<u8>)>, zip_name: String, path: &Path) {
    if let Ok(entry) = text_entry(zip_name, path) {
        entries.push(entry);
    }
}

fn create_archive(dir: &Path, stamp: u64) -> Result<(PathBuf, File)> {
    let mut path = dir.join(format!("larp-logs-{stamp}.zip"));
    let mut suffix = 1u64;
    loop {
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("larp-logs-{stamp}-{suffix}.zip"));
                suffix += 1;
            }
            Err(e) => return Err(e).with_context(|| format!("creating {}", path.display())),
        }
    }
}

fn write_zip(mut f: File, entries: &[(String, Vec<u8>)]) -> Result<()> {
    let mut central = Vec::new();
    let mut offset = 0u32;

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;

        // Local file header
        let mut local = Vec::with_capacity(30 + name_bytes.len());
        local.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes()); // version needed
        local.extend_from_slice(&0u16.to_le_bytes()); // flags
        local.extend_from_slice(&0u16.to_le_bytes()); // method = Store
        local.extend_from_slice(&0u16.to_le_bytes()); // mod time
        local.extend_from_slice(&0u16.to_le_bytes()); // mod date
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes()); // extra len
        local.extend_from_slice(name_bytes);

        f.write_all(&local)?;
        f.write_all(data)?;

        // Central directory header
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method = Store
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        offset = offset.wrapping_add((local.len() + data.len()) as u32);
    }

    let cd_offset = offset;
    let cd_size = central.len() as u32;
    f.write_all(&central)?;

    // End of central directory record
    let count = entries.len() as u16;
    f.write_all(&0x0605_4B50u32.to_le_bytes())?;
    f.write_all(&0u16.to_le_bytes())?;
    f.write_all(&0u16.to_le_bytes())?;
    f.write_all(&count.to_le_bytes())?;
    f.write_all(&count.to_le_bytes())?;
    f.write_all(&cd_size.to_le_bytes())?;
    f.write_all(&cd_offset.to_le_bytes())?;
    f.write_all(&0u16.to_le_bytes())?;
    Ok(())
}

/// The controls file larp reads, the first of its places that is a file,
/// in the order `gameinput::mouse` tries them: `LARP_CONTROLS_INI`
/// (`explicit`, trimmed), `<root>\controls.ini`,
/// `<root>\data\7952987A\controls.ini`, `<bin>\controls.ini`, then the working folder's (`cwd`).
fn controls_file(
    explicit: Option<&str>,
    root: &Path,
    bin_dir: &Path,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    let explicit = explicit.map(str::trim).filter(|p| !p.is_empty()).map(PathBuf::from);
    explicit
        .into_iter()
        .chain([
            root.join("controls.ini"),
            root.join("data").join("7952987A").join("controls.ini"),
            bin_dir.join("controls.ini"),
        ])
        .chain(cwd.map(|d| d.join("controls.ini")))
        .find(|p| p.is_file())
}

/// The data folders to take each title's `crashes.log` and `settings.ini`
/// from, with the folder name they get in the zip: the one larp uses
/// (`configured`, `larp_core::Config`'s: `LARP_DATA_DIR`, else the user's
/// folder) as `data`, and without the variable (`env_set`) the folder beside
/// larp as well, which the launchers point the variable at.
fn data_dirs(configured: Option<PathBuf>, env_set: bool, root: &Path) -> Vec<(&'static str, PathBuf)> {
    let beside = root.join("data");
    match configured {
        Some(dir) if env_set || dir == beside => vec![("data", dir)],
        Some(dir) => vec![("data", dir), ("data-beside-larp", beside)],
        None => vec![("data", beside)],
    }
}

fn collect_logs(
    entries: &mut Vec<(String, Vec<u8>)>,
    root: &Path,
    bin_dir: &Path,
    play_log: Option<&Path>,
    data_dir: Option<&Path>,
) -> Result<()> {
    let selected = if let Some(path) = play_log {
        anyhow::ensure!(path.is_file(), "play log is not a regular file: {}", path.display());
        entries.push(text_entry("launcher/play.log".into(), path)
            .with_context(|| format!("reading the launcher play log {}", path.display()))?);
        Some(path.canonicalize()?)
    } else {
        None
    };
    let stall = data_dir
        .and_then(|dir| dir.join("stalls.log").canonicalize().ok())
        .filter(|path| path.is_file() && Some(path) != selected.as_ref());
    if let Some(path) = &stall {
        add_text_file(entries, "data/stalls.log".into(), path);
    }
    let selected_logs = [selected, stall];
    // 1. logs\*.log beside larp
    for dir in [root.join("logs"), bin_dir.join("logs")] {
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("log")) {
                    if let Some(name) = p.file_name().map(|n| n.to_string_lossy().into_owned()) {
                        if p.canonicalize().is_ok_and(|file| selected_logs.contains(&Some(file))) {
                            continue;
                        }
                        add_text_file(entries, format!("logs/{name}"), &p);
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn run(play_log: Option<&Path>) -> Result<()> {
    let exe = std::env::current_exe().context("locating larp.exe")?;
    let bin_dir = exe.parent().unwrap_or_else(|| Path::new("."));
    let root = bin_dir.parent().unwrap_or(bin_dir);

    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let data_dir = std::env::var_os("LARP_DATA_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    collect_logs(&mut entries, root, bin_dir, play_log, data_dir.as_deref())?;
    let mut add_file = |zip_name: String, path: &Path| add_text_file(&mut entries, zip_name, path);

    // 2. options.ini & controls.ini
    let options = root.join("options.ini");
    if options.is_file() {
        add_file("options.ini".to_owned(), &options);
    }
    let explicit = std::env::var("LARP_CONTROLS_INI").ok();
    if let Some(controls) = controls_file(explicit.as_deref(), root, bin_dir, std::env::current_dir().ok().as_deref()) {
        add_file("controls.ini".to_owned(), &controls);
    }

    // 3. data\*\crashes.log & settings.ini
    let configured = larp_core::Config::load().ok().map(|c| c.data_dir);
    for (prefix, data_dir) in data_dirs(configured, data_dir.is_some(), root) {
        if let Ok(rd) = fs::read_dir(&data_dir) {
            for ent in rd.flatten() {
                let sub = ent.path();
                if sub.is_dir() {
                    let title_id = sub.file_name().unwrap_or_default().to_string_lossy();
                    for fname in ["crashes.log", "settings.ini"] {
                        let p = sub.join(fname);
                        if p.is_file() {
                            add_file(format!("{prefix}/{title_id}/{fname}"), &p);
                        }
                    }
                }
            }
        }
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let out_dir = if root.join("logs").is_dir() {
        root.join("logs")
    } else {
        root.to_path_buf()
    };
    let (zip_path, file) = create_archive(&out_dir, stamp)?;
    if let Err(error) = write_zip(file, &entries) {
        let _ = fs::remove_file(&zip_path);
        return Err(error);
    }

    for (name, _) in &entries {
        println!("in the zip: {name}");
    }
    if entries.is_empty() {
        println!("No log files found yet.");
    }
    let kb = fs::metadata(&zip_path).map_or(0, |m| m.len()).div_ceil(1024);
    println!("Logs zipped ({kb} KB): {}", zip_path.display());
    println!("Review the archive before sharing it.");
    Ok(())
}

#[cfg(test)]
mod encoding_tests {
    use super::{add_text_file, decode_text};

    #[test]
    fn launcher_log_outside_the_package_is_collected_once_without_its_neighbors() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("larp-zip-external-{}", std::process::id()));
        let logs = root.join("logs");
        let external = root.join("external logs");
        fs::create_dir_all(&logs).unwrap();
        fs::create_dir_all(&external).unwrap();
        let active = external.join("custom run.txt");
        let log = r"/home/host-user/session Z:\home\another-user\data";
        let utf16: Vec<u8> = [0xfeff].into_iter()
            .chain(log.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        fs::write(&active, utf16).unwrap();
        fs::write(external.join("unrelated.log"), "other application").unwrap();
        let packaged = logs.join("play.log");
        fs::write(&packaged, "packaged").unwrap();
        let collect = |path| {
            let mut entries = Vec::new();
            super::collect_logs(&mut entries, &root, &root.join("bin"), path, None).unwrap();
            entries.sort();
            entries
        };
        assert_eq!(collect(Some(active.as_path())), vec![
            ("launcher/play.log".to_owned(), br"/home/<user>/session Z:\home\<user>\data".to_vec()),
            ("logs/play.log".to_owned(), b"packaged".to_vec()),
        ]);
        assert_eq!(collect(Some(packaged.as_path())), vec![("launcher/play.log".to_owned(), b"packaged".to_vec())]);
        assert_eq!(collect(None), vec![("logs/play.log".to_owned(), b"packaged".to_vec())]);
        let collision = root.join("larp-logs-42.zip");
        fs::write(&collision, "source log").unwrap();
        let (dest, file) = super::create_archive(&root, 42).unwrap();
        drop(file);
        assert_ne!(dest, collision);
        assert_eq!(fs::read_to_string(collision).unwrap(), "source log");
        fs::remove_dir_all(root).unwrap();
    }

    /// A play.log written as UTF-16 LE (with its byte order mark) goes into
    /// the zip, decoded, with the profile path in it redacted. It was left
    /// out before: `fs::read_to_string` refused it and nothing said so.
    #[test]
    fn a_utf16_play_log_is_included_and_redacted() {
        let text = r"INFO mods: C:\Users\Example Name\Larp\bin\larp.exe".to_owned()
            + "\r\nERROR device removed\r\n";
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let dir = std::env::temp_dir().join(format!("larp-ziplogs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        let path = dir.join("play.log");
        std::fs::write(&path, &bytes).expect("the log written");
        let mut entries = Vec::new();
        add_text_file(&mut entries, "logs/play.log".to_owned(), &path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(entries.len(), 1, "the log is in the zip");
        let got = String::from_utf8(entries[0].1.clone()).expect("UTF-8 in the zip");
        assert_eq!(
            got,
            r"INFO mods: C:\Users\<user>\Larp\bin\larp.exe".to_owned()
                + "\r\nERROR device removed\r\n"
        );
    }

    #[test]
    fn every_encoding_decodes() {
        let be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("é ok".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(decode_text(&be), "é ok", "UTF-16 BE");
        // Cut off after an odd byte, and a lone surrogate: each a U+FFFD.
        assert_eq!(
            decode_text(&[0xFF, 0xFE, b'o', 0, b'k', 0, b'!']),
            "ok\u{FFFD}"
        );
        assert_eq!(decode_text(&[0xFF, 0xFE, 0x00, 0xD8, b'a', 0]), "\u{FFFD}a");
        assert_eq!(
            decode_text(b"\xEF\xBB\xBFkey = 1"),
            "key = 1",
            "UTF-8 without its mark"
        );
        assert_eq!(decode_text("plain é".as_bytes()), "plain é");
        // A code-page byte (0xE9, é in Windows-1252) is replaced, the rest kept.
        assert_eq!(
            decode_text(b"caf\xE9 crash at +0x19f4f58"),
            "caf\u{FFFD} crash at +0x19f4f58"
        );
    }
}

#[cfg(test)]
mod place_tests {
    use super::{controls_file, data_dirs};
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-ziplogs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir
    }

    #[test]
    fn configured_stall_log_is_optional_redacted_and_collected_once() {
        let root = scratch("stall");
        let data = root.join("run data");
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("private.log"), "unrelated").unwrap();
        let collect = |play_log, data_dir: &Path| {
            let mut entries = Vec::new();
            super::collect_logs(&mut entries, &root, &root.join("bin"), play_log, Some(data_dir)).unwrap();
            entries
        };
        assert!(collect(None, &data).is_empty());
        let stall = data.join("stalls.log");
        std::fs::write(&stall, "GPU stall in /home/player/run").unwrap();
        let redacted = b"GPU stall in /home/<user>/run".to_vec();
        assert_eq!(collect(None, &data), vec![("data/stalls.log".into(), redacted.clone())]);
        assert_eq!(collect(Some(&stall), &data), vec![("launcher/play.log".into(), redacted.clone())]);
        let logs = root.join("logs");
        std::fs::create_dir(&logs).unwrap();
        std::fs::copy(&stall, logs.join("stalls.log")).unwrap();
        assert_eq!(collect(None, &logs), vec![("data/stalls.log".into(), redacted)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The controls file larp loads, in larp's order: `LARP_CONTROLS_INI`,
    /// beside the folder of `bin`, the title's data folder there, then `bin`.
    #[test]
    fn the_controls_file_is_the_one_larp_reads() {
        let root = scratch("controls");
        let bin = root.join("bin");
        let title = root.join("data").join("7952987A");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&title).unwrap();
        assert_eq!(controls_file(None, &root, &bin, None), None);
        // The working folder comes last, as in the game's loader.
        let cwd = root.join("cwd");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(cwd.join("controls.ini"), "w").unwrap();
        assert_eq!(controls_file(None, &root, &bin, Some(&cwd)), Some(cwd.join("controls.ini")));
        std::fs::write(bin.join("controls.ini"), "a").unwrap();
        assert_eq!(controls_file(None, &root, &bin, None), Some(bin.join("controls.ini")));
        assert_eq!(controls_file(None, &root, &bin, Some(&cwd)), Some(bin.join("controls.ini")));
        std::fs::write(title.join("controls.ini"), "b").unwrap();
        assert_eq!(controls_file(None, &root, &bin, None), Some(title.join("controls.ini")));
        std::fs::write(root.join("controls.ini"), "c").unwrap();
        assert_eq!(controls_file(None, &root, &bin, None), Some(root.join("controls.ini")));
        let elsewhere = root.join("mine.ini");
        std::fs::write(&elsewhere, "d").unwrap();
        let given = format!(" {} ", elsewhere.display());
        assert_eq!(controls_file(Some(&given), &root, &bin, None), Some(elsewhere.clone()));
        // A path given that is not there: larp goes on to its own places.
        let missing = root.join("missing.ini").display().to_string();
        assert_eq!(controls_file(Some(&missing), &root, &bin, None), Some(root.join("controls.ini")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Without `LARP_DATA_DIR` larp keeps its data in the user's folder
    /// (`larp_core::Config`): that one is taken, and the folder beside larp
    /// too, as the launchers use it. With the variable, that folder only.
    #[test]
    fn the_data_folders_are_the_ones_larp_writes() {
        let root = Path::new("L:/Larp");
        let user = PathBuf::from("U:/AppData/Local/larp/data");
        assert_eq!(
            data_dirs(Some(user.clone()), false, root),
            vec![("data", user.clone()), ("data-beside-larp", root.join("data"))]
        );
        let set = PathBuf::from("D:/saves");
        assert_eq!(data_dirs(Some(set.clone()), true, root), vec![("data", set)]);
        // The launchers point the variable beside larp: one folder, once.
        assert_eq!(data_dirs(Some(root.join("data")), false, root), vec![("data", root.join("data"))]);
        assert_eq!(data_dirs(None, false, root), vec![("data", root.join("data"))]);
    }
}
