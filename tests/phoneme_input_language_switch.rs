// tests/phoneme_input_language_switch.rs
//
// `_^_<lang>` words in `[[ ]]` phoneme input. C `SwitchLanguage` selects that language's phoneme
// table for the words after it and nothing switches back at the end; `MakePhonemeList` drops a
// switch to the table in use and a switch that another switch follows; an unknown language
// selects nothing. Expected values are what C espeak-ng master (f0fb11a8) produces: `-q -x`,
// `-q --ipa` and the PCM of `-w` (byte count and FNV-1a 64 hash). The events field is not
// checked: the event transcript reads the brackets as text.

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use mask_rows::{assert_rows, Row, IPA, WAV, X};

const CHECKED: u8 = X | IPA | WAV;

const ROWS: &[Row] = &[
    (
        "en",
        "[[ _^_de h ]]",
        "(de) h",
        "(de) h",
        16918,
        0x0f8d_c02d_b54c_10f4,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_de h _^_en b ]]",
        "(de) h (en) b",
        "(de) h (en) b",
        18908,
        0xa7b2_5666_5d51_aa54,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ b _^_de h _^_en d ]]",
        "b (de) h (en) d",
        "b (de) h (en) d",
        20692,
        0x1da6_cbd8_6a63_127f,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_zz h _^_en b ]]",
        "h b",
        "h b",
        19350,
        0x7d64_357a_3974_f704,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_de _^_en b ]]",
        "b",
        "b",
        14956,
        0xbf7d_8565_31e5_cc15,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ h _^_de ]]",
        "h (de)",
        "h (de)",
        16918,
        0x1082_683b_874c_5f04,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_fr b _^_ru d ]]",
        "(fr) b (ru) d",
        "(fr) b (ru) d",
        17356,
        0xcdad_b021_f9c4_2c4e,
        0,
        CHECKED,
    ),
    (
        "de",
        "[[ _^_en h _^_de b ]]",
        "(en) h (de) p",
        "(en) h (de) p",
        22338,
        0x6847_f7bc_6d88_9098,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_en ,:: b ]]",
        "b",
        "b",
        14956,
        0xbf7d_8565_31e5_cc15,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_de ,:: b ]]",
        "(de) p",
        "(de) p",
        18694,
        0x7f6a_a54d_3b30_9f91,
        0,
        CHECKED,
    ),
];

const TEXT: u8 = X | IPA;

const SETTLED_ROWS: &[Row] = &[
    (
        "en",
        "[[ _^_it som:a ]]",
        "(it) somm'a",
        "(it) sommˈa",
        0,
        0,
        0,
        TEXT,
    ),
    (
        "pt-pt",
        "[[ _^_it som:a ]]",
        "(it) somm'a",
        "(it) sommˈa",
        0,
        0,
        0,
        TEXT,
    ),
    (
        "pt-pt",
        "[[ _^_pt a ]]",
        "(pt) 'a",
        "(pt) ˈa",
        0,
        0,
        0,
        TEXT,
    ),
    (
        "pt-br",
        "[[ _^_pt ba'ta ]]",
        "bat'a",
        "batˈa",
        0,
        0,
        0,
        TEXT,
    ),
    ("pt-pt", "[[ _^_zz a ]]", "'a", "ˈa", 0, 0, 0, TEXT),
    ("pt-pt", "[[ _^_pt-br a ]]", "'a", "ˈa", 0, 0, 0, TEXT),
    (
        "pt-pt",
        "[[ a _^_pt-br a ]]",
        "a a 'a",
        "a a ˈa",
        0,
        0,
        0,
        TEXT,
    ),
    ("de", "[[ a _^_zz b ]]", "'a a p", "ˈa a p", 0, 0, 0, TEXT),
    (
        "de",
        "[[ _^_pt a _^_en a ]]",
        "(pt) 'a (en) a",
        "(pt) ˈa (en) a",
        0,
        0,
        0,
        TEXT,
    ),
    (
        "fr",
        "[[ _^_pt a _^_en a ]]",
        "(pt) 'a (en) a",
        "(pt) ˈa (en) a",
        0,
        0,
        0,
        TEXT,
    ),
    (
        "pt-pt",
        "[[ _^_pt a _^_en a ]]",
        "(pt) a (en) 'a",
        "(pt) a (en) ˈa",
        0,
        0,
        0,
        TEXT,
    ),
    (
        "pt-br",
        "[[ _^_pt a _^_en a ]]",
        "a (en) 'a",
        "a (en) ˈa",
        0,
        0,
        0,
        TEXT,
    ),
    ("en", "[[ 'ba ]]", "b'a", "bˈa", 0, 0, 0, TEXT),
    ("en", "[[ ,ba'ta ]]", "b,at'a", "bˌatˈa", 0, 0, 0, TEXT),
    ("en", "[[ b,a'ta ]]", "b,at'a", "bˌatˈa", 0, 0, 0, TEXT),
];

#[test]
fn switched_tables_and_stress_marks_follow_c() {
    assert_rows(SETTLED_ROWS, |row| row.7);
}

#[test]
fn language_switch_words_follow_c() {
    assert_rows(ROWS, |row| row.7);
}
