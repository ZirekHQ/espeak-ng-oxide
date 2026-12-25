// With `-g`, C adds a gap before a word break inside a word only when a sound follows it. Its
// regressive voicing and phoneme programs do not look ahead into the gap. Expected WAV lengths
// are C f0fb11a8 output.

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

/// Voice, text, `-x` output and WAV length with `-g 5`.
const PROGRAM_ROWS: &[(&str, &str, &str, usize)] = &[
    ("en", "[[_^_de]] dog cat", "(de)_ d'Y:g_ k'at_", 43292),
    ("it", "a [[_^_de]] dog cat", "a_ (de)_ d'og_ k'at_", 47196),
    ("fr", "[[_^_de]] dog cat", "(de)_ d'o:g_ k'a_", 37466),
    ("en", "[[_^_de]] dog the", "(de)_ d'Y:g_ D'UR_", 44402),
    ("en", "[[_^_de]] dog", "(de)_ d'Y:k_", 31310),
    ("de", "dog cat", "d'o:k_ k'A:t_", 46392),
    ("ru", "to foo", "(en)t@_ f'u:(ru)_", 39874),
    ("ru", "an apple", "(en)a#n_ 'ap@L(ru)_", 39306),
    ("ru", "of the end", "(en)0vDI2_ 'End(ru)_", 42814),
    ("hy", "to foo", "(en)t@_ f'u:(hy)_", 40840),
];

const SYLLABIC_ROWS: &[(&str, &str, &str, usize)] = &[
    ("en-us", "[[l||-u]]", "l_ 'u_", 29758),
    ("en-us", "the [[ l||-u ]] a", "D@2_ l_ u_ 'eI_", 45632),
    ("en", "[[l||-m]] a", "l_ m_ 'eI_", 34200),
    ("fr", "[[l||-u]]", "l-_ 'u_", 28426),
    ("en", "a [[-l]] the", "eI_ l_ D'@_", 39144),
    ("en", "a [[-l,n]] the", "eI_ ln_ D'@_", 43528),
    ("en", "a [[-]] the", "eI_ D'@_", 34522),
    ("en", "a [[l]] the", "a#_ l_ D'@_", 38214),
];

/// List phrases joined by a hyphen: the gap follows the phrase, unless a hyphen joins the next word.
const PHRASE_ROWS: &[(&str, &str, &str, usize)] = &[
    ("nl", "al-qaeda.", "_|Al_:k'AjdA_", 41904),
    ("nl", "mise-en y", "m'izA~_ _!'EI_", 43582),
    ("nl", "ja-al-qaeda-ja", "j'a:Al_:k'AjdAj'a:_", 59126),
    ("da", "check-in", "tjEk'in_", 37818),
    ("da", "check-in nu", "tjEk'in_ n'?u_", 47898),
    ("da", "check-in, nu", "tjEk'in_\nn'?u_", 56438),
    ("da", "check-in-nu", "tjEk'inn'?u_", 45200),
];

fn run(voice: &str, text: &str, gap: &str, output: &[&str]) -> Vec<u8> {
    let out = cli::espeak_cli()
        .args(["-v", voice, "-g", gap])
        .args(output)
        .arg(text)
        .output()
        .expect("run");
    assert!(out.status.success(), "{voice} {text}");
    out.stdout
}

fn assert_rows(rows: &[(&str, &str, &str, usize)]) {
    if repo_data::load(|dir| std::fs::metadata(dir.join("de_dict"))).is_none() {
        return;
    }
    let mut wrong = Vec::new();
    for &(voice, text, phonemes, bytes) in rows {
        let x = run(voice, text, "5", &["-q", "-x"]);
        let x = String::from_utf8_lossy(&x).trim().to_string();
        let len = run(voice, text, "5", &["--stdout"]).len();
        if (x.as_str(), len) != (phonemes, bytes) {
            wrong.push(format!("{voice} {text}: {x} {len}, C {phonemes} {bytes}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_phoneme_program_reads_past_a_gap_like_c() {
    assert_rows(PROGRAM_ROWS);
}

#[test]
fn a_syllabic_mark_reaches_past_a_gap_like_c() {
    assert_rows(SYLLABIC_ROWS);
}

#[test]
fn a_gap_follows_a_hyphenated_phrase_like_c() {
    assert_rows(PHRASE_ROWS);
}

#[test]
fn a_gap_inside_a_word_matches_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("uk_dict"))).is_none() {
        return;
    }
    for &(voice, text, bytes) in ROWS {
        let wav = run(voice, text, "17", &["--stdout"]);
        assert_eq!(wav.len(), bytes, "{voice} {text}");
    }
    let x = run("uk", "з комою", "17", &["-q", "-x"]);
    assert_eq!(String::from_utf8_lossy(&x).trim(), "s_ kom'oju_");
}
