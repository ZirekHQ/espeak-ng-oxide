// `-b 4` text ends at its first zero byte, as C's `strlen` length ends it, and keeps only the
// whole UCS-2 units before that byte. Expected output comes from C espeak-ng f0fb11a8.

#[path = "common/cli.rs"]
mod cli;
#[path = "common/fnv.rs"]
mod fnv;
#[path = "common/scratch.rs"]
mod scratch;

use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};

const PRIVET_MIR: &[u8] = b"\x3f\x04\x40\x04\x38\x04\x32\x04\x35\x04\x42\x04\x0a\x00\
\x3c\x04\x38\x04\x40\x04\x0a\x00";
const A_B: &[u8] = b"a\x00\x0a\x00b\x00\x0a\x00";
const RU: [&str; 6] = ["-v", "ru", "-b", "4", "-q", "-x"];

fn run_with_stdin(args: &[&str], input: &[u8]) -> Output {
    let mut child = cli::espeak_cli()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut stdin = child.stdin.take().expect("stdin");
    stdin.write_all(input).expect("write");
    drop(stdin);
    let out = child.wait_with_output().expect("wait");
    assert!(out.status.success(), "{args:?}: {}", out.status);
    out
}

fn run_with_file(args: &[&str], path: &Path) -> Output {
    let out = cli::espeak_cli()
        .args(args)
        .arg("-f")
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .expect("run");
    assert!(out.status.success(), "{args:?}: {}", out.status);
    out
}

#[cfg(unix)]
fn run_with_fifo(args: &[&str], input: &[u8]) -> Output {
    let dir = scratch::Scratch::new();
    let fifo = dir.join("in.fifo");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo");
    assert!(made.success());
    let child = cli::espeak_cli()
        .args(args)
        .arg("-f")
        .arg(&fifo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&fifo)
        .and_then(|mut writer| writer.write_all(input))
        .expect("write fifo");
    let out = child.wait_with_output().expect("wait");
    assert!(out.status.success(), "{args:?}: {}", out.status);
    out
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn stdin_lines_keep_only_units_before_the_first_zero_byte() {
    let out = run_with_stdin(&RU, PRIVET_MIR);
    assert_eq!(stdout(&out), "p@-r;iv;'et\n\n\n");
}

#[cfg(unix)]
#[test]
fn fifo_lines_keep_only_units_before_the_first_zero_byte() {
    let out = run_with_fifo(&RU, PRIVET_MIR);
    assert_eq!(stdout(&out), "p@-r;iv;'et\n\n\n");
}

#[test]
fn a_file_ends_at_its_first_zero_byte() {
    let dir = scratch::Scratch::new();
    let cases: [(&[u8], &str); 2] = [
        (PRIVET_MIR, "p@-r;iv;'et\n"),
        (b"\x3f\x04\x00\x04\x40\x04", "p'E\n"),
    ];
    for (i, (bytes, expected)) in cases.into_iter().enumerate() {
        let path = dir.join(format!("ucs2_{i}.txt"));
        std::fs::write(&path, bytes).expect("write");
        assert_eq!(stdout(&run_with_file(&RU, &path)), expected, "{bytes:02x?}");
    }
}

#[test]
fn ascii_ucs2_lines_render_c_wav_on_stdin() {
    let out = run_with_stdin(&["-b", "4", "--stdout"], A_B);
    assert_eq!(
        (out.stdout.len(), fnv::fnv1a(&out.stdout)),
        (968, 0x7e71_01fc_01df_ecc6)
    );
}

#[cfg(unix)]
#[test]
fn ascii_ucs2_lines_render_c_wav_from_a_fifo() {
    let out = run_with_fifo(&["-b", "4", "--stdout"], A_B);
    assert_eq!(
        (out.stdout.len(), fnv::fnv1a(&out.stdout)),
        (968, 0x7e71_01fc_01df_ecc6)
    );
}
