//! Single words and phoneme input that end the text, on the clause reader path.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;
#[path = "common/reader_rows_text.rs"]
mod reader_rows_text;

use reader_rows::Row;
use reader_rows_default::assert_reader_rows;
use reader_rows_text::assert_reader_rows_with;

/// One input with the C output it must match.
type Case = (&'static str, &'static str, &'static str, &'static str);

fn check(cases: &[Case]) {
    let rows: Vec<Row<'_>> = cases
        .iter()
        .map(|&(voice, input, ipa, x)| Row { voice, input, ipa: Some(ipa), x: Some(x), ..Row::default() })
        .collect();
    assert_reader_rows(&rows);
}

#[test]
fn a_malayalam_chillu_alone_keeps_its_devoiced_ending() {
    check(&[("ml", "ൿ", "ˈik\n", "_'ik\n"), ("ml", "കൎ", "ˈik\n", "_'ik\n")]);
}

#[test]
fn a_spelled_text_mode_letter_adds_its_rules_reading() {
    check(&[
        ("xex", "dd", "dˌoːdinddˈoːdind\n", "d,o:dindd'o:dind\n"),
        ("xex", "kk", "kˌuːkankkˈuːkank\n", "k,u:kankk'u:kank\n"),
    ]);
}

#[test]
fn phoneme_input_keeps_its_lengtheners() {
    let row = |input, ipa, x| Row { voice: "de", input, ipa: Some(ipa), x: Some(x), ..Row::default() };
    let rows = [row("[[ma::]]", "mˈaː\n", "m'a:\n"), row("[[m::a]]", "mːˈa\n", "m:'a\n")];
    assert_reader_rows_with(&rows, |translator| translator.set_phoneme_input(true));
}
