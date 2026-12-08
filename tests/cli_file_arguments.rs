#![cfg(unix)]

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("espeak-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {err}", self.0.display());
        }
    }
}

fn run(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .env("ESPEAK_DATA_PATH", env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .output()
        .expect("spawn")
}

fn assert_ran(out: &Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn non_utf8(dir: &Path, name: &[u8]) -> PathBuf {
    dir.join(OsStr::from_bytes(name))
}

fn attached(option: &str, path: &Path) -> OsString {
    let mut word = OsString::from(option);
    word.push(path);
    word
}

#[test]
fn file_names_that_are_not_utf8_are_used_as_given() {
    let dir = Scratch::new("non-utf8-names");
    let text = non_utf8(&dir.0, b"in-\xff.txt");
    let wave = non_utf8(&dir.0, b"out-\xfe.wav");
    let phonemes = non_utf8(&dir.0, b"pho-\xfd.txt");
    std::fs::write(&text, "hello").expect("text");
    let out = run(&[
        OsStr::new("-x"),
        OsStr::new("-f"),
        text.as_os_str(),
        &attached("-w", &wave),
        &attached("--phonout=", &phonemes),
    ]);
    assert_ran(&out);
    assert!(std::fs::read(&wave).expect("wave").len() > 44);
    assert!(!std::fs::read(&phonemes).expect("phonemes").is_empty());
}

#[test]
fn a_named_pipe_receives_the_wave_with_placeholder_sizes() {
    let dir = Scratch::new("wave-pipe");
    let pipe = dir.0.join("out.fifo");
    let made = Command::new("mkfifo").arg(&pipe).status().expect("mkfifo");
    assert!(made.success());
    let reader = {
        let pipe = pipe.clone();
        std::thread::spawn(move || std::fs::read(pipe).expect("read pipe"))
    };
    let out = run(&[OsStr::new("-w"), pipe.as_os_str(), OsStr::new("hello")]);
    assert_ran(&out);
    let piped = reader.join().expect("reader");
    let streamed = run(&[OsStr::new("--stdout"), OsStr::new("hello")]);
    assert!(piped.len() > 44);
    assert_eq!(piped, streamed.stdout);
}

#[test]
fn load_reads_a_voice_file_past_39_characters() {
    let dir = Scratch::new("long-load-path");
    let nested = dir.0.join("a-directory-name-well-past-the-c-limit");
    std::fs::create_dir_all(&nested).expect("nested");
    let voice = nested.join("my-voice");
    std::fs::write(&voice, "name mine\nlanguage en\n").expect("voice");
    assert!(voice.as_os_str().len() > 39);
    let out = run(&[
        OsStr::new("-q"),
        OsStr::new("-x"),
        OsStr::new("--load"),
        OsStr::new("-v"),
        voice.as_os_str(),
        OsStr::new("hello"),
    ]);
    assert_ran(&out);
    assert!(!out.stdout.is_empty());
}
