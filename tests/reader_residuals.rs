// Reader-path differences from C that the parity run on the plain entry points exposed.

#[path = "common/reader_rows.rs"]
mod reader_rows;

use reader_rows::{assert_reader_rows_tuned, Row};

fn rows(rows: &[(&'static str, &'static str, &'static str)]) {
    let rows: Vec<Row<'_>> = rows.iter().map(|&(voice, input, x)| Row { voice, input, x: Some(x), ..Row::default() }).collect();
    assert_reader_rows_tuned(&rows, |_| {}, |_| {});
}

// C `IsBracket` knows no fullwidth or presentation form, so one only separates words.
#[test]
fn a_fullwidth_bracket_does_not_pause() {
    rows(&[
        ("en", "a\u{ff09}b", "a# b'i:\n"),
        ("en", "\u{ff09}b", "b'i:\n"),
        ("en", "a \u{ff08}b", "a# b'i:\n"),
        ("en", "a \u{ff02}b", "a# b'i:\n"),
        ("en", "don\u{ff07}t", "d'0n t'i:\n"),
        ("en", "1\u{ff09}2", "w'0n t'u:\n"),
        ("fi", "a\n\n\u{2014}\u{ff09}b", "'a:\n_:_:b'e:\n"),
    ]);
}

// To C such a bracket is still a word, so a dash after one at clause start pauses.
#[test]
fn a_dash_after_a_fullwidth_bracket_pauses() {
    rows(&[
        ("en", "\u{ff08}--I", "_:_:'aI\n"),
        ("en", "\u{ff08} - I", "_:_:'aI\n"),
        ("en", "-\u{ff08}--I", "_:_:'aI\n"),
    ]);
}
