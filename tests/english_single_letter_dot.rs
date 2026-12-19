//! C's `TranslateWord2` marks any single English letter but `i` as `FLAG_ALLOW_DOT`, so a dot
//! after it ends the clause with the short abbreviation pause. A letter whose lookup matches
//! only flags (`C` → `$abbrev $allcaps`) loses the flag. Expected values come from C
//! `espeak-ng` f0fb11a8.

use espeak_ng::Translator;

#[path = "common/reader_rows.rs"]
mod reader_rows;

use reader_rows::{assert_reader_rows_tuned, Row};

fn row<'a>(input: &'a str, x: &'a str, wav: (usize, u64)) -> Row<'a> {
    Row {
        voice: "en",
        input,
        x: Some(x),
        wav: Some(wav),
        ..Row::default()
    }
}

#[test]
fn a_dot_after_a_single_english_letter_keeps_the_abbreviation_pause() {
    let rows = [
        row("a.", "'eI\n", (8742, 0xa6866d33100b7bfa)),
        row("A.", "'eI\n", (8742, 0xa6866d33100b7bfa)),
        row("x .", "'Eks\n", (12716, 0xf91ee8109dad44f3)),
        row("b. c", "b'i: s'i:\n", (32632, 0x7a3f2f011dfb4832)),
        row("z. Q.", "z'Ed\nkj'u:\n", (27628, 0xeb885b12fae0dbf2)),
    ];
    assert_reader_rows_tuned(&rows, |_: &mut Translator| {}, |_| {});
}

#[test]
fn the_letter_i_and_a_flags_only_match_end_the_sentence() {
    let rows = [
        row("i.", "'aI\n", (24652, 0xf02a487adee69405)),
        row("I.", "'aI\n", (24652, 0xf02a487adee69405)),
        row("C.", "s'i:\n", (25896, 0x440898ef0cb45661)),
    ];
    assert_reader_rows_tuned(&rows, |_: &mut Translator| {}, |_| {});
}
