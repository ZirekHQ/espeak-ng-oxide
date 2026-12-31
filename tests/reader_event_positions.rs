// Sentence numbers and text positions of events on the clause reader path, compared with C
// `TranslateClause` and `Generate`. Hashes are C values.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;

use reader_rows::{assert_reader_rows_tuned, Row};
use reader_rows_default::assert_reader_rows;

fn event_rows(input: &'static str, hashes: &[(&'static str, u64)]) -> Vec<Row<'static>> {
    hashes
        .iter()
        .map(|&(voice, hash)| Row {
            voice,
            input,
            events: Some(hash),
            ..Row::default()
        })
        .collect()
}

#[test]
fn a_letter_behind_a_named_quote_keeps_c_events() {
    let rows: Vec<Row<'_>> = [
        event_rows("\"$", &[("ga", 0xb6ec941443216696)]),
        event_rows("\u{bb}D", &[("ko", 0x89d64cdebcb5ce8e)]),
        event_rows("\u{201e}\u{10d0}\u{10db}", &[("sq", 0xa7e5f858ac1b177d)]),
        event_rows("\"\u{bbf}\u{bb4}", &[("am", 0x679df9dcda7a0f0e)]),
        event_rows("\u{bb}\u{ad6d}", &[("am", 0x089c1796530c52f5)]),
        event_rows("\u{2018}\u{b4}", &[("de", 0xa383334b6aa2ba77)]),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert_reader_rows_tuned(
        &rows,
        |_| {},
        |engine| engine.set_punctuation_list(Some(Vec::new())),
    );
}

#[test]
fn a_time_with_seconds_before_a_dot_keeps_c_events() {
    assert_reader_rows(&event_rows(
        "12:00:00. x",
        &[
            ("en", 0x72ab1bf00a2c6e19),
            ("de", 0x96c82bac79f689e2),
            ("fr", 0x67a270332beadcf1),
            ("es", 0x525e028d87f156eb),
            ("ru", 0xc31cbc74508f6207),
            ("ku", 0x37a7610a5c30a83a),
            ("it", 0x54e38b83e5e7bd78),
            ("pt", 0x9b72d267a2593ee4),
            ("nl", 0x140446169c3ada7f),
            ("pl", 0x6ea6041fc06c2760),
            ("ja", 0xfff809b5e6329d6c),
        ],
    ));
}

#[test]
fn a_minute_glued_to_a_comma_keeps_c_events() {
    assert_reader_rows(&event_rows(
        "02:30,b",
        &[
            ("en", 0x5196285824f55ecd),
            ("de", 0x3dc33b9a9ecaa707),
            ("fr", 0xc94cfd2de13ccf1f),
            ("es", 0xd5560b54a85e0534),
            ("ru", 0xa0edd1bc934f428d),
            ("ku", 0x2aff3440bc675020),
            ("it", 0xd0f1618954f05ed5),
            ("pt", 0xb79e83ca8a799576),
            ("nl", 0x236cbb6d12bcfed4),
            ("pl", 0x95d78d59a1df6821),
            ("uk", 0x0b7a4b1bfb5c06c1),
            ("ja", 0x1613d62e98a70ced),
        ],
    ));
}

#[test]
fn a_one_digit_minute_before_a_dot_keeps_c_events() {
    assert_reader_rows(&event_rows(
        "02:3. b",
        &[
            ("en", 0xf99635bcb743b8d9),
            ("de", 0xc3250bca08f1a68f),
            ("fr", 0x3a8650720a7ad8f1),
            ("es", 0x9d5554ebba6e6083),
            ("ru", 0xa09bc0c07662362c),
            ("ku", 0xa7a87d45d0f2a3fc),
            ("it", 0xcb5ac3f6b3d36f4f),
            ("pt", 0xf761d4bcdb9b8bb6),
            ("nl", 0x405b8da1f9749a46),
            ("pl", 0x68526a66652cd9f0),
            ("uk", 0x4db1ff19d3e50aa5),
            ("ja", 0x374114b293a6fd9e),
        ],
    ));
}

#[test]
fn a_letter_after_a_number_that_ends_with_a_pause_keeps_c_events() {
    assert_reader_rows(&event_rows("3 b", &[("ja", 0xa67bef6b385a9479)]));
}

#[test]
fn a_command_before_symbols_keeps_c_events() {
    assert_reader_rows(&[
        Row {
            voice: "hu",
            input: "\u{1}+5P",
            wav: Some((13582, 0xd6f1977e8bd23edd)),
            events: Some(0xec0cc1bfb7375fb3),
            ..Row::default()
        },
        Row {
            voice: "is",
            input: "\u{1}50S\n\n",
            wav: Some((68354, 0xaa1dc0b8cb832bed)),
            events: Some(0x2bf1ab885ca2021a),
            ..Row::default()
        },
        Row {
            voice: "de",
            input: "\u{200b}\u{1}0B --\u{2019}\u{2026}\n\n",
            wav: Some((23548, 0x25638d71c857c755)),
            events: Some(0x5eadbb4b26b54472),
            ..Row::default()
        },
    ]);
}

#[test]
fn a_leading_zero_before_an_ordinal_dot_keeps_c_events() {
    let mut rows = event_rows(
        "05. b",
        &[
            ("de", 0xae170691c51e3c56),
            ("nl", 0xf2cf9864abd2de3f),
            ("hu", 0xe152c20b8102a1a1),
        ],
    );
    rows.extend(event_rows(
        "00. b",
        &[
            ("de", 0x7260aa0b77f357f0),
            ("nl", 0x7d37548438583a92),
            ("hu", 0x4b2b00471920461a),
            ("da", 0x18282254ea5908f5),
        ],
    ));
    assert_reader_rows(&rows);
}

#[test]
fn a_word_behind_a_silent_ordinal_ending_keeps_c_events() {
    let mut rows = event_rows(
        "21st cat",
        &[
            ("cmn", 0x0d09ebd6923a418f),
            ("ru", 0x1c7177bb1d8fa940),
            ("hi", 0x6a732a1485ad5751),
            ("yue", 0xfad0d97900a352a7),
            ("ko", 0xa8804bc9bbb74d99),
            ("ta", 0xf722ddb69523460e),
            ("ka", 0x2ead59c81f46f102),
            ("ar", 0xfc95395dfc013104),
        ],
    );
    rows.extend(event_rows(
        "21st x",
        &[
            ("cmn", 0xd907a7ead80a18ec),
            ("yue", 0x9be92cf65437b15f),
            ("ka", 0xd58f1fe54cc6bd45),
        ],
    ));
    assert_reader_rows(&rows);
}

#[test]
fn a_silent_ordinal_ending_inside_a_clause_keeps_c_events() {
    let mut rows = event_rows(
        "cat 21st dog",
        &[
            ("cmn", 0xd890546b9da3c6c4),
            ("ru", 0x07c5e531cec7afbc),
            ("hi", 0x2c83b434df295cf3),
            ("yue", 0x378a30fdc6e7e29c),
            ("ko", 0x918aeedfbfbcc4cd),
            ("ta", 0x79b5fa1bffc8bda4),
            ("ka", 0x1a72c0c3c97538c6),
            ("ar", 0x7d4869ce3aed5c31),
        ],
    );
    rows.extend(event_rows(
        "hello 21st, 22nd cat",
        &[
            ("cmn", 0xaaf99cc09371a296),
            ("ru", 0xfa854c74ce8c46c7),
            ("hi", 0xa51ff4c6d2371fb9),
            ("yue", 0x54872ef4c5c5b9d5),
            ("ko", 0x5dad51ec24c674b3),
            ("ta", 0xb0c78666a8fc3498),
            ("ka", 0xc32ba270c81722b7),
            ("ar", 0x8c595b30518eb551),
        ],
    ));
    assert_reader_rows(&rows);
}
