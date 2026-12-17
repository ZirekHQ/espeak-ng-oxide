// With `-m -w <file> --split=1`, an open `<voice>` still applies to the next stdin line. The
// expected size is C (f0fb11a8) `espeak-ng -m -w out.wav --split=1` of the same input.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;
#[path = "common/scratch.rs"]
mod scratch;

use std::io::Write;
use std::process::Stdio;

#[test]
fn a_split_wav_keeps_the_open_voice_across_lines() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("de_dict"))).is_none() {
        return;
    }
    let dir = scratch::Scratch::new();
    let mut child = cli::espeak_cli()
        .args(["-m", "--split=1", "-w"])
        .arg(dir.join("o.wav"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"<voice name=\"de\">hallo\nwelt\n")
        .expect("write");
    assert!(child.wait().expect("wait").success());
    let bytes = std::fs::read(dir.join("o_01.wav")).expect("wav");
    assert_eq!(bytes.len(), 58610);
}
