// `-m` audio of a word that switches language inside an SSML `<voice>`, against C espeak-ng
// master (f0fb11a8). Expected values come from `espeak-ng -D -m -v <base> -w out.wav <text>`:
// the sample count ((file bytes - 44) / 2) and the FNV-1a 64 hash of the PCM bytes.

#[path = "common/cli.rs"]
mod cli;
#[path = "common/fnv.rs"]
mod fnv;
mod repo_data;
#[path = "common/scratch.rs"]
mod scratch;

use std::io::Write;
use std::process::Stdio;

use fnv::fnv1a;

fn render(base: &str, text: &str) -> Vec<u8> {
    let dir = scratch::Scratch::new();
    let path = dir.join("out.wav");
    let status = cli::espeak_cli()
        .args(["-D", "-m", "-v", base, "-w"])
        .arg(&path)
        .arg(text)
        .status()
        .expect("run");
    assert!(status.success());
    let bytes = std::fs::read(&path).expect("wav");
    bytes[44..].to_vec()
}

fn render_stdin(text: &str) -> Vec<u8> {
    let mut child = cli::espeak_cli()
        .args(["-m", "--stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(text.as_bytes())
        .expect("write");
    let out = child.wait_with_output().expect("wait");
    assert!(out.status.success());
    out.stdout[44..].to_vec()
}

fn mismatch(text: &str, pcm: &[u8], n: usize, hash: u64) -> Option<String> {
    assert!(!pcm.is_empty(), "{text:?}: no audio");
    (pcm.len() / 2 != n || fnv1a(pcm) != hash)
        .then(|| format!("{text:?}: {} samples (C {n})", pcm.len() / 2))
}

fn has_data() -> bool {
    ["en_dict", "fr_dict", "de_dict", "ru_dict"]
        .iter()
        .all(|d| repo_data::load(|dir| std::fs::metadata(dir.join(d))).is_some())
}

/// C's `phonSWITCH` names a phoneme table; the switched word reads that table, the base
/// voice's included, whichever voice the SSML selected (#246).
#[test]
fn switched_word_in_ssml_voice_matches_c() {
    if !has_data() {
        return;
    }
    let cases: &[(&str, &str, usize, u64)] = &[
        (
            "en",
            "<voice name=\"fr\">week</voice>",
            7029,
            0x5ed5_8e5f_20a5_ddf4,
        ),
        (
            "en",
            "<voice name=\"fr\">hallo welt</voice>",
            11935,
            0x9428_793c_317c_9b4c,
        ),
        (
            "de",
            "<voice name=\"fr\">x week</voice>",
            13367,
            0x1af9_cd60_40c2_107f,
        ),
        (
            "en",
            "<speak><voice name=\"ru\">week mir</voice></speak>",
            20293,
            0xf0f3_fb19_a585_962d,
        ),
        (
            "fr",
            "<voice name=\"de\">Haus</voice> week",
            21609,
            0x4c98_bf63_c2e6_a8cb,
        ),
        (
            "en",
            "<voice name=\"de\">Haus</voice> <voice name=\"fr\">week</voice>",
            15126,
            0xe615_7470_6543_57a3,
        ),
    ];
    let bad: Vec<String> = cases
        .iter()
        .filter_map(|&(base, text, n, hash)| mismatch(text, &render(base, text), n, hash))
        .collect();
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}

/// The report of #246: `printf '<voice name="fr">hallo\nwelt\n' | espeak-ng -m --stdout`.
#[test]
fn switched_word_on_stdin_matches_c() {
    if !has_data() {
        return;
    }
    let text = "<voice name=\"fr\">hallo\nwelt\n";
    let pcm = render_stdin(text);
    let bad = mismatch(text, &pcm, 26575, 0x11fe_3116_3ec0_cf96);
    assert!(bad.is_none(), "differs from C: {}", bad.unwrap_or_default());
}
