// With `-g`, C adds a gap before a word break inside a word only when a sound follows it, and its
// regressive voicing does not see the gaps. Expected WAV lengths are C f0fb11a8 output.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

const ROWS: &[(&str, &str, usize)] = &[
    ("en", "2", 35582),
    ("en", "21", 62312),
    ("en", "1234", 146_510),
    ("de", "21", 76180),
    ("fr", "2", 29132),
    ("uk", ";", 113_258),
    ("uk", "з комою", 72922),
    ("uk", "з кіт", 69496),
];

fn run(voice: &str, text: &str, output: &[&str]) -> Vec<u8> {
    let out = cli::espeak_cli()
        .args(["-v", voice, "-g", "17"])
        .args(output)
        .arg(text)
        .output()
        .expect("run");
    assert!(out.status.success(), "{voice} {text}");
    out.stdout
}

#[test]
fn a_gap_inside_a_word_matches_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("uk_dict"))).is_none() {
        return;
    }
    for &(voice, text, bytes) in ROWS {
        let wav = run(voice, text, &["--stdout"]);
        assert_eq!(wav.len(), bytes, "{voice} {text}");
    }
    let x = run("uk", "з комою", &["-q", "-x"]);
    assert_eq!(String::from_utf8_lossy(&x).trim(), "s_ kom'oju_");
}
