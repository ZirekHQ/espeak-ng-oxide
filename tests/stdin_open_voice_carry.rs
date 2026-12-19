// With `-m`, C calls `espeak_Synth` per stdin line; `InitText2` keeps the translator, so an
// open `<voice>` still applies to the next line. Expected values are C (f0fb11a8) output.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

use std::io::Write;
use std::process::Stdio;

const OPEN_VOICE: &str = "<speak><voice name=\"de\">hallo\nwelt</voice></speak>\n";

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
    output.stdout
}

fn has_data() -> bool {
    repo_data::load(|dir| std::fs::metadata(dir.join("de_dict"))).is_some()
}

#[test]
fn an_open_voice_translates_the_next_line() {
    if !has_data() {
        return;
    }
    let out = String::from_utf8(run_stdin(&["-m", "-q", "-x"], OPEN_VOICE)).expect("utf8");
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        ["", "h'alo:", "v'Elt", "", ""]
    );
}

#[test]
fn an_open_voice_renders_the_next_line_like_c() {
    if !has_data() {
        return;
    }
    let wav = run_stdin(&["-m", "--stdout"], OPEN_VOICE);
    assert_eq!(wav.len(), 58918);
}

#[test]
fn the_voice_a_line_closes_does_not_carry_on() {
    if !has_data() {
        return;
    }
    let out = String::from_utf8(run_stdin(
        &["-m", "-q", "-x"],
        "<voice name=\"de\">hallo\nwelt\n</voice>welt\nwelt\n",
    ))
    .expect("utf8");
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        ["", "h'alo:", "v'Elt", "", "w'Elt", "w'Elt"]
    );
}
