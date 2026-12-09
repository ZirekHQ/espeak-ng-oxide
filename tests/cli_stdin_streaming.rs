// Default stdin mode announces each line as it arrives, as C's `fgets` loop
// does, instead of waiting for EOF.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(30);

#[test]
fn the_first_line_is_announced_before_the_second_is_written() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let mut child = cli::espeak_cli()
        .args(["-q", "--ipa", "-v", "en"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut out = BufReader::new(child.stdout.take().expect("stdout"));
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for _ in 0..2 {
            let mut line = String::new();
            if out.read_line(&mut line).is_err() || tx.send(line).is_err() {
                return;
            }
        }
    });

    stdin.write_all(b"one\n").expect("write");
    stdin.flush().expect("flush");
    let first = rx.recv_timeout(WAIT);
    if first.is_err() {
        child.kill().expect("kill");
        child.wait().expect("reap");
        reader.join().expect("reader");
        panic!("no output for the first line while stdin stayed open");
    }
    assert_eq!(first.expect("first").trim(), "wˈɒn");

    stdin.write_all(b"two\n").expect("write");
    drop(stdin);
    let second = rx.recv_timeout(WAIT).expect("second line");
    assert_eq!(second.trim(), "tˈuː");
    reader.join().expect("reader");
    assert!(child.wait().expect("wait").success());
}
