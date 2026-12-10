// Speaking stdin to a WAV stream renders each line as C's `fgets` loop reads it, so audio
// reaches the reader while stdin stays open. Expected sizes and FNV-1a 64 hashes come from
// C espeak-ng f0fb11a8 fed `one\ntwo\n`.

#[path = "common/cli.rs"]
mod cli;
#[path = "common/fnv.rs"]
mod fnv;

use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(30);
const WAV_HEADER: usize = 44;

struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn(args: &[&str]) -> Reaped {
    Reaped(
        cli::espeak_cli()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn"),
    )
}

fn forward_chunks(mut stdout: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 1 << 16];
        while let Ok(n @ 1..) = stdout.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    rx
}

fn receive_past(rx: &mpsc::Receiver<Vec<u8>>, out: &mut Vec<u8>, at_least: usize) {
    let deadline = Instant::now() + WAIT;
    while out.len() <= at_least {
        let left = deadline.saturating_duration_since(Instant::now());
        let chunk = rx
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("only {} bytes while stdin stayed open", out.len()));
        out.extend(chunk);
    }
}

fn speak_two_lines(args: &[&str]) -> Vec<u8> {
    let mut child = spawn(args);
    let mut stdin = child.0.stdin.take().expect("stdin");
    let rx = forward_chunks(child.0.stdout.take().expect("stdout"));
    let mut out = Vec::new();

    stdin.write_all(b"one\n").expect("write");
    stdin.flush().expect("flush");
    receive_past(&rx, &mut out, WAV_HEADER);

    stdin.write_all(b"two\n").expect("write");
    drop(stdin);
    let deadline = Instant::now() + WAIT;
    while let Ok(chunk) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        out.extend(chunk);
    }
    out
}

#[test]
fn stdout_wav_carries_the_first_line_before_the_second_is_written() {
    let cases: [(&[&str], usize, u64); 2] = [
        (&["--stdout"], 55498, 0xf0eb_bc60_960e_00f8),
        (&["-x", "--stdout"], 55508, 0x65e3_8d4e_cb22_7eba),
    ];
    for (args, len, hash) in cases {
        let out = speak_two_lines(args);
        assert_eq!((out.len(), fnv::fnv1a(&out)), (len, hash), "{args:?}");
    }
}
