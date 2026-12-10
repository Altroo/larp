#[path = "../src/own_log.rs"]
mod own_log;

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().unwrap();
    let markers = PathBuf::from(args.next().unwrap());
    assert!(std::io::stdout().is_terminal() && std::io::stderr().is_terminal());
    own_log::keep();
    if mode == "first" {
        println!("first launch");
        std::io::stdout().flush().unwrap();
        std::fs::write(markers.join("ready"), b"ready").unwrap();
        let deadline = Instant::now() + Duration::from_secs(45);
        while !markers.join("finish").exists() {
            assert!(Instant::now() < deadline, "timed out waiting for the second launch");
            std::thread::sleep(Duration::from_millis(25));
        }
        eprintln!("first exit");
    } else {
        assert_eq!(mode, "second");
        println!("second");
    }
}
