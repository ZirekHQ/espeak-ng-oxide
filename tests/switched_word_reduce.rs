// tests/switched_word_reduce.rs
//
// C's `MakePhonemeList` runs the phoneme programs of a switched word with the clause's
// translator, so `StressCondition` (`synthdata.c`) reads the first language's `LOPT_REDUCE`.
// Russian and Ukrainian (`Translator_Russian`) set bit 1, which treats the most stressed
// syllable of an unstressed word as stressed: English `a#` then takes its `ChangePhoneme(a)`
// branch.  Expected values are what C espeak-ng master (f0fb11a8) produces: `-q -x`,
// `-q --ipa`, the PCM of `-w` (byte count and FNV-1a 64 hash) and the word/sentence/end events
// (FNV-1a 64 hash of the transcript lines).

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

#[path = "common/cli.rs"]
mod cli;

use mask_rows::{assert_rows, Row, ALL};

const ROWS: &[Row] = &[
    (
        "ru",
        "a foo",
        "(en)a f'u:(ru)",
        "(en)a fˈuː(ru)",
        31318,
        0xf19ca27767fb6f9c,
        0xbdc800e80443c316,
        ALL,
    ),
    (
        "ru",
        "a big foo",
        "(en)a b'Ig f'u:(ru)",
        "(en)a bˈɪɡ fˈuː(ru)",
        43208,
        0x98e9ee320217c424,
        0x98a934aa3f78914b,
        ALL,
    ),
    (
        "ru",
        "a x",
        "(en)a 'Eks(ru)",
        "(en)a ˈɛks(ru)",
        30834,
        0x447518be8cad124a,
        0x0a523904bf3660ec,
        ALL,
    ),
    (
        "uk",
        "a b c",
        "(en)a b'i: s'i:(uk)",
        "(en)a bˈiː sˈiː(uk)",
        51608,
        0x7b7a39e51e4b5607,
        0xe24d23e9e90908bf,
        ALL,
    ),
    (
        "uk",
        "a foo",
        "(en)a f'u:(uk)",
        "(en)a fˈuː(uk)",
        42968,
        0x27e07aba4d30a5b5,
        0x5647542c7a258fd5,
        ALL,
    ),
];

#[test]
fn switched_words_reduce_with_the_clause_language() {
    assert_rows(ROWS, |row| row.7);
}

/// C's `option_wordgap` puts a pause between switched words before their programs run, so
/// English `~` links no `r` to `ac`.
#[test]
fn word_gap_parts_switched_words() {
    let out = cli::espeak_cli()
        .args(["-q", "--ipa", "-g", "10", "-v", "hy", "--", "~ac"])
        .output()
        .expect("run cli");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "(en)tˈɪldə ˌeɪsˈiː(hy)\n"
    );
}
