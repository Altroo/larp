#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct Package(PathBuf);

impl Drop for Package {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn packaged_executable_names_the_missing_built_shader() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("larp-package-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let package = Package(root);
    let shaders = package.0.join("bin/shader-replace");
    fs::create_dir_all(&shaders).unwrap();
    let exe = package.0.join("bin/larp.exe");
    fs::copy(env!("CARGO_BIN_EXE_larp"), &exe).unwrap();
    let input = package.0.join("input");
    fs::create_dir(&input).unwrap();

    let built = include_str!(concat!(env!("OUT_DIR"), "/shader-replacements.txt"));
    let outputs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shader-replace");
    for name in built.lines() {
        fs::copy(outputs.join(name), shaders.join(name)).unwrap();
    }
    let run = || {
        let output = Command::new(&exe)
            .current_dir(&package.0)
            .env("LARP_SHADER_REPLACE", &shaders)
            .env("LARP_LOG", "warn")
            .env("NO_COLOR", "1")
            .arg("translate")
            .arg(&input)
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{log}");
        log
    };
    let warning = "files built for this executable are missing";
    let complete = run();
    assert!(!complete.contains(warning), "{complete}");

    let removed = built
        .lines()
        .next()
        .expect("at least one built replacement");
    fs::remove_file(shaders.join(removed)).unwrap();
    let incomplete = run();
    let warnings: Vec<_> = incomplete
        .lines()
        .filter(|line| line.contains(warning))
        .collect();
    assert_eq!(warnings.len(), 1, "{incomplete}");
    let missing_field = format!("missing={removed}");
    assert!(
        warnings[0]
            .split_whitespace()
            .any(|field| field == missing_field),
        "{incomplete}"
    );
}
