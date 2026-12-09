// Default stdin mode announces each line as it arrives, as C's `fgets` loop
// does, instead of waiting for EOF.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;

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

    stdin.write_all(b"one\n").expect("write");
    stdin.flush().expect("flush");
    let mut first = String::new();
    out.read_line(&mut first).expect("first line");
    assert_eq!(first.trim(), "wˈɒn");

    stdin.write_all(b"two\n").expect("write");
    drop(stdin);
    let mut second = String::new();
    out.read_line(&mut second).expect("second line");
    assert_eq!(second.trim(), "tˈuː");
    assert!(child.wait().expect("wait").success());
}
