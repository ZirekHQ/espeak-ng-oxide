// tests/titlecase_letter_names.rs
//
// C's `TranslateClause` splits a word before an upper-case letter with `iswupper`, which is
// `ucd_isupper` and so counts the titlecase letters `ǅ` and `ǲ`; Lojban marks stress with them
// instead. `TranslateLetter` names a
// letter it has no name for by its hex digits, looked up with `LookupLetter` control 1 (no
// vowel break) in the main voice `translator`, and encodes them with the speaking language's
// phoneme table.  Expected values are what C espeak-ng master (f0fb11a8) produces: `-q -x`,
// `-q --ipa`, the PCM of `-w` (byte count and FNV-1a 64 hash) and the word/sentence/end events
// (FNV-1a 64 hash of the transcript lines).

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use mask_rows::c_fields::{differing_fields, Expected};
use mask_rows::{assert_rows, Row, ALL};

const ROWS: &[Row] = &[
    (
        "en",
        "aǅb",
        "a# l,Et3_|w,0n_|s,i:_|s,Iks_:b'i:",
        "ɐ lˌɛtəwˌɒnsˌiːsˌɪksbˈiː",
        72530,
        0x3d49fefc59fd5235,
        0x960c6cf07748cccc,
        ALL,
    ),
    (
        "de",
        "abǅcd",
        "_!_|ap b,u:xStA:b@_|_,aIns_|ts'e:_|z,Eks_:ts,e:d'e:",
        "ap bˌuːxʃtɑːbəˌaɪnstsˈeːzˌɛkstsˌeːdˈeː",
        107636,
        0xa2357183ade402d8,
        0x8f55e0feee12e0b0,
        ALL,
    ),
    (
        "nl",
        "ǅx ǅ",
        "l,Et@r_|,e:n_|s'e:_|z,Es_:'Iks l'Et@r_|'e:n_|s'e:_|z'Es_:",
        "lˌɛtərˌeːnsˈeːzˌɛsˈɪks lˈɛtərˈeːnsˈeːzˈɛs",
        112080,
        0xe58f15d917aade40,
        0x2de92e9d90cb7411,
        ALL,
    ),
    (
        "ru",
        "Mr. ǲx",
        "(en)m'Ist3 l,et@_|Vz,it_|'ef_|tR;,i_:'Eks(ru)",
        "(en)mˈɪstə lˌetəʌzˌitˈeftrʲˌiˈɛks(ru)",
        90344,
        0xd31bcd7b565456a6,
        0x6359cb43a5aebfee,
        ALL,
    ),
    (
        "ru",
        "ǅx ǅ",
        "(en)l,et@_|Vz,it_|s'i:_|S,aas;3_:'Eks l'et@_|Vz'it_|s'i:_|S'aas;3_:(ru)",
        "(en)lˌetəʌzˌitsˈiːʃˌaʂəˈɛks lˈetəʌzˈitsˈiːʃˈaʂə(ru)",
        131916,
        0x1b8a00383121a854,
        0xfaa22ddbfd697c2d,
        ALL,
    ),
    (
        "jbo",
        "ABǅcd",
        "'ab_dS_!d_!",
        "ˈabdʃd",
        47028,
        0x0e8f7b1ab5e2e959,
        0xfb564cedf77097a1,
        ALL,
    ),
    (
        "jbo",
        "a ǅ",
        "_!,a _:(en)str,Es(jbo)l,et@_|p,a_|S@_|x'a_:",
        "ˌa (en)stɹˌɛs(jbo)lˌetəpˌaʃəxˈa",
        96928,
        0x6b7b3c8e14970fe9,
        0xd8a71afe67f528df,
        ALL,
    ),
    (
        "de",
        "ꙮ",
        "b'u:xStA:b@_|'A:_|z'Eks_|z'Eks_|'e:_:",
        "bˈuːxʃtɑːbəˈɑːzˈɛkszˈɛksˈeː",
        83288,
        0x933bac3eec7f034b,
        0x82de40e71e640bd1,
        ALL,
    ),
    (
        "nl",
        "ꙮ",
        "l'Et@r_|'a:_|z'Es_|z'Es_|'e:_:",
        "lˈɛtərˈaːzˈɛszˈɛsˈeː",
        67786,
        0xc0991380e39e3ca2,
        0x4bfb1f33a0c894ae,
        ALL,
    ),
];

#[test]
fn titlecase_and_unnamed_letters_match_c() {
    assert_rows(ROWS, |row| row.7);
}

/// C's `TranslateLetter` and `FLAG_FIRST_UPPER` test `iswupper`, so `-k3` raises the pitch for
/// a titlecase letter as for a capital.
#[test]
fn k3_raises_pitch_for_titlecase_letters() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let want = Expected {
        x: Some("a# l,Et3_|w,0n_|s,i:_|s,Iks_:b'i:_"),
        ipa: Some("ɐ lˌɛtəwˌɒnsˌiːsˌɪksbˈiː"),
        wav: Some((73638, 0x472bc33097a444b0)),
        events: None,
    };
    let differing = differing_fields(&["-v", "en", "-k3"], "en", "aǅb", &want);
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}
