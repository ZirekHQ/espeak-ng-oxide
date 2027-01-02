// C calls `espeak_Synth` per stdin line, and `word_phonemes` keeps the last word of the line
// before, which an unknown `_^_name` switch repeats. Expected values are C (f0fb11a8) output for
// `-m -q -x`, and the PCM of `-m --stdout` (byte count and FNV-1a 64 hash).

#[path = "common/cli.rs"]
mod cli;
#[path = "common/fnv.rs"]
mod fnv;
mod repo_data;

use std::io::Write;
use std::process::Stdio;

const WAV_HEADER: usize = 44;

/// Voice, `-g`, stdin, `-x` output, PCM byte count and hash.
type Row<'a> = (&'a str, &'a str, &'a str, &'a str, (usize, u64));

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

fn assert_rows(rows: &[Row<'_>]) {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    for &(voice, gap, input, text, pcm) in rows {
        let voice_args = ["-m", "-v", voice, "-g", gap];
        let phonemes = run_stdin(&[&voice_args[..], &["-q", "-x"]].concat(), input);
        assert_eq!(
            String::from_utf8_lossy(&phonemes),
            text,
            "{voice} {input:?}"
        );
        let wav = run_stdin(&[&voice_args[..], &["--stdout"]].concat(), input);
        let samples = wav.get(WAV_HEADER..).expect("header");
        assert_eq!(
            (samples.len(), fnv::fnv1a(samples)),
            pcm,
            "{voice} {input:?}"
        );
    }
}

#[test]
fn an_unknown_switch_repeats_the_last_word_of_the_line_before() {
    assert_rows(&[
        (
            "en",
            "0",
            "cat\n[[_^_zz]]\n",
            "k'at\nk'at\n",
            (55324, 0x766f_217d_7dec_4ebd),
        ),
        (
            "en",
            "0",
            "cat. dog\n[[_^_zz]]\n[[_^_zz]] a\n",
            "k'at d'0g\nd'0g\nd'0g 'eI\n",
            (97394, 0x3ae1_1800_4ded_b7c1),
        ),
        (
            "en",
            "5",
            "cat\n[[_^_zz]]\n",
            "k'at_\nk'at_\n",
            (59908, 0x7028_83ad_ee16_a1dd),
        ),
        (
            "ru",
            "0",
            "кот cat\n[[_^_zz]]\n",
            "k'ot (en)k'at(ru)\nk'At\n",
            (63916, 0xdc86_6834_a191_d13c),
        ),
        (
            "cmn",
            "0",
            "好\n[[_^_zz]]\n",
            "X'Au214_|\nX'Au214_|\n",
            (55788, 0x69e6_5877_ea75_331f),
        ),
    ]);
}

#[test]
fn an_unknown_switch_repeats_the_last_phoneme_input_of_the_line_before() {
    assert_rows(&[
        (
            "en",
            "0",
            "[[_^_fr a]]\n[[_^_zz]]\n",
            "(fr) 'a\n'a\n",
            (44604, 0xf296_1181_8d9e_248f),
        ),
        (
            "en",
            "0",
            "[[_^_fr]]\n[[_^_zz a]]\n",
            "(fr)\n(fr) 'a\n",
            (36254, 0x340a_f0fd_b980_390b),
        ),
    ]);
}

#[test]
fn a_line_of_punctuation_keeps_the_last_word_and_empty_input_clears_it() {
    assert_rows(&[
        (
            "en",
            "0",
            "cat\n...\n[[_^_zz]]\n",
            "k'at\n\nk'at\n",
            (55632, 0x5557_ad40_c249_b8cd),
        ),
        (
            "en",
            "0",
            "[[||]]\n[[_^_zz]]\ncat\n",
            "\n\nk'at\n",
            (54192, 0x9e25_1405_3fe5_de8b),
        ),
        (
            "en",
            "0",
            "cat\n[[||]]\n[[_^_zz]]\n",
            "k'at\n\n\n",
            (54192, 0x813a_3a08_d530_57eb),
        ),
    ]);
}

#[test]
fn a_line_of_silent_markup_clears_the_last_word_and_a_break_keeps_it() {
    assert_rows(&[
        (
            "en",
            "0",
            "cat\n<mark name=\"m\"/>\n[[_^_zz]] dog\n",
            "k'at\n\nd'0g\n",
            (66626, 0x330e_c251_ab04_1db2),
        ),
        (
            "en",
            "0",
            "cat\n<emphasis></emphasis>\n[[_^_zz]] dog\n",
            "k'at\n\nd'0g\n",
            (67242, 0xe88e_207d_353c_a152),
        ),
        (
            "en",
            "0",
            "cat\n<prosody rate=\"fast\"></prosody>\n[[_^_zz]] dog\n",
            "k'at\n\nd'0g\n",
            (66626, 0x330e_c251_ab04_1db2),
        ),
        (
            "en",
            "0",
            "cat\n<break/>\n[[_^_zz]] dog\n",
            "k'at\n\n\nk'at d'0g\n",
            (67080, 0x6f49_f8aa_9f13_0ed5),
        ),
    ]);
}
