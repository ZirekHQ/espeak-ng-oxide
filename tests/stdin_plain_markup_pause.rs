// Expected values are C (f0fb11a8) output for stdin read without `-m`.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

use std::io::Write;
use std::process::Stdio;

const CLOSING_TAG: &str = "<speak>hello\n</speak>\n";
const SLASH_MID_LINE: &str = "x </b c\n</p>\n";

fn run_stdin(args: &[&str], input: &str) -> Vec<u8> {
    let mut child = cli::espeak_cli()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("write");
    let output = child.wait_with_output().expect("wait");
    assert!(output.status.success(), "{:?}", output.status);
    assert!(!output.stdout.is_empty(), "no output for {input:?}");
    output.stdout
}

fn has_data() -> bool {
    repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_some()
}

fn phonemes(input: &str) -> String {
    String::from_utf8(run_stdin(&["-q", "-x"], input)).expect("utf8")
}

#[test]
fn a_line_starting_with_a_closing_tag_pauses_after_slash_like_c() {
    if !has_data() {
        return;
    }
    assert_eq!(
        phonemes(CLOSING_TAG),
        "_:_:sp'i:k_:_: h@l'oU\nsl'aS_:_: sp'i:k\n"
    );
    assert_eq!(run_stdin(&["--stdout"], CLOSING_TAG).len(), 102_768);
}

#[test]
fn a_slash_after_a_word_pauses_after_slash_like_c() {
    if !has_data() {
        return;
    }
    assert_eq!(
        phonemes(SLASH_MID_LINE),
        "'Eks sl'aS_:_: b'i: s'i:\nsl'aS_:_: p'i:\n"
    );
    assert_eq!(run_stdin(&["--stdout"], SLASH_MID_LINE).len(), 107_738);
}
