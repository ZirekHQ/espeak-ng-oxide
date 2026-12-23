// C `SwitchLanguage` in `[[ ]]` input selects only a phoneme table, kept to the clause end and read
// by `SetWordStress`, `MakePhonemeList` and `CalcPitches`. Expected values are C f0fb11a8 output;
// events are not checked because the event transcript reads the brackets as text.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use espeak_ng::Translator;
use mask_rows::{assert_rows, Row, IPA, WAV, X};

const CHECKED: u8 = X | IPA | WAV;

const ROWS: &[Row] = &[
    (
        "en",
        "[[ _^_fr a ]] [[ _^_en i: ]] [[ i: ]]",
        "(fr) 'a (en) i:; i:",
        "(fr) ˈa (en) iː iː",
        29480,
        0xd469_1700_1b0e_7227,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ i: ]] [[ _^_fr a ]] [[ i: ]] x",
        "i: (fr) a i:; 'Iks",
        "iː (fr) a iː ˈɪks",
        38810,
        0x9aa8_bc17_bdd5_c86b,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_fr a ]] hello",
        "(fr) a h'@l@",
        "(fr) a hˈələ",
        32792,
        0x798a_7d8c_c850_5737,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_fr a ]], hello",
        "(fr) 'a\nh@l'oU",
        "(fr) ˈa\nhəlˈəʊ",
        47632,
        0x82fd_c5d7_4054_ac37,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_base2 a ]] x",
        "(base2) a '@ks",
        "(base2) a ˈəks",
        30870,
        0x89b2_08df_0817_b637,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_pt-pt a a ]]",
        "(pt-pt) a 'a",
        "(pt-pt) a ˈa",
        25824,
        0x0820_2ae5_27f9_619a,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ _^_de h _^_en ]] [[ i: ]]",
        "(de) h (en) 'i:",
        "(de) h (en) ˈiː",
        26324,
        0xc369_ef6f_b044_2683,
        0,
        CHECKED,
    ),
];

#[test]
fn a_switched_table_carries_to_the_clause_end_like_c() {
    assert_rows(ROWS, |row| row.7);
}

fn word_gap_x(text: &str) -> String {
    let out = cli::espeak_cli()
        .args(["-v", "en", "-g", "10", "-q", "-x", text])
        .output()
        .expect("run");
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .expect("utf8")
        .trim()
        .to_string()
}

#[test]
fn a_table_switch_survives_a_change_of_the_dictionary_condition() {
    const TEXT: &str = "[[ _^_base2 r- ]]";
    let Some(mut translator) = repo_data::load(|dir| Translator::new("en", Some(dir))) else {
        return;
    };
    translator.set_phoneme_input(true);
    let before = translator.text_to_ipa(TEXT).expect("ipa");
    assert_eq!(before, "(base2) ˈr̩");
    translator.options.dict_condition ^= 1 << 5;
    assert_eq!(translator.text_to_ipa(TEXT).expect("ipa"), before);
}

#[test]
fn word_gaps_around_switched_phoneme_input_match_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("de_dict"))).is_none() {
        return;
    }
    assert_eq!(word_gap_x("[[ h a ]]"), "h_ 'a_");
    assert_eq!(
        word_gap_x("[[ _^_de h _^_en ]] [[ _^_de h ]]"),
        "(de)_ h_ h_"
    );
    assert_eq!(
        word_gap_x("[[ _^_fr a ]] [[ _^_en i: ]] [[ i: ]]"),
        "(fr)_ 'a_ (en)_ i:_ i:_"
    );
}
