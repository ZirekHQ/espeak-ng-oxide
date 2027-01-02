// tests/foreign_script_letters.rs
//
// A letter from a script the voice does not read is named by the language
// `alphabets[]` assigns to that script, with the alphabet's name first; a word
// the rules cannot read is spelled letter by letter.  Expected output is from
// C espeak-ng master.

mod repo_data;

use espeak_ng::Translator;

fn check(cases: &[(&str, &str, &str)]) {
    let mut failures = Vec::new();
    for &(lang, text, expected) in cases {
        let Some(t) = repo_data::load(|dir| Translator::new(lang, Some(dir))) else {
            return;
        };
        let got = t.text_to_ipa(text).unwrap();
        if got != expected {
            failures.push(format!("{lang} {text:?}: got {got:?}, C says {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn cyrillic_is_named_in_english() {
    check(&[
        ("ku", "д", "(en)sɪɹˈɪlɪkdˈɛː(ku)"),
        ("de", "д", "kyːrˈɪlɪʃ(en)dˈɛː(de)"),
        (
            "fr",
            "Привет",
            "(en)sɪɹˈɪlɪkpˈɛː sɪɹˈɪlɪkˈɛr sɪɹˈɪlɪkˈɪː sɪɹˈɪlɪkvˈɛː sɪɹˈɪlɪkjˈɛː sɪɹˈɪlɪktˈɛː(fr)",
        ),
    ]);
}

#[test]
fn han_letters_say_the_script_and_the_voices_word_for_letter() {
    check(&[
        ("ku", "中", "(en)tʃˈaɪniːz(ku)tipa"),
        ("de", "中", "çiːnˈeːzɪʃbˈuːxʃtɑːbə"),
    ]);
}

#[test]
fn a_switched_letter_keeps_the_alphabet_name_in_the_voice_table() {
    check(&[
        ("ku", "क", "(en)hˈɪndi(ku)kˈə"),
        ("de", "த", "(en)tˈamɪl(de)tˈɛ"),
    ]);
}

#[test]
fn a_word_that_ends_in_a_combining_mark_is_cut_before_another_script() {
    check(&[
        ("en", "B\u{301}Я", "b jˈaː"),
        ("en", "ca\u{301}Я", "kˈa jˈaː"),
        ("en", "catB\u{301}Я", "kˈat b jˈaː"),
        ("en", "B\u{301}Ω", "b ˈəʊmɪɡə"),
        ("en", "क्cat", "(hi)k(en) kˈat"),
        ("hi", "क्cat", "k(en)kˈat(hi)"),
        ("ml", "യ്BJP", "jˈɨ(en)bˌiːdʒˌeɪpˈiː(ml)"),
        (
            "vi",
            "ca\u{301}Я ca",
            "kˈaːɜ (en)sɪ1ɹˈɪ1lɪ1kjˈaː1(vi) kˈaː7",
        ),
    ]);
}

#[test]
fn a_hangul_syllable_is_cut_by_its_first_jamo() {
    check(&[
        ("ko", "가\u{308}", "ɡˈɐ"),
        ("ko", "가\u{301}", "ɡˈɐ"),
        ("ko", "\u{308}가", "qˈɐ"),
        ("ko", "가a", "ɡˈɐ(en)ˈeɪ(ko)"),
        ("ko", "a가", "(en)ˈeɪ(ko)ɡˈɐ"),
        ("ko", "한글abc", "hˈɐnqɯɫ(en)ˌeɪbˌiːsˈiː(ko)"),
        ("ko", "ㄱa", "ɡijˈʌq(en)ˈeɪ(ko)"),
        ("ko", "ㄱ가", "ɡqˈɐ"),
        ("ko", "Я가", "(en)sɪɹˈɪlɪkjˈaː(ko) ɡˈɐ"),
    ]);
}

#[test]
fn a_word_after_a_reading_that_ends_in_a_pause_starts_a_new_word() {
    check(&[
        (
            "yue",
            "\u{2801}é",
            "(en)bɹˈeɪ1l(yue)jˈa1t  (en)ˌiː1ɐɐkjˈuː1t(yue)",
        ),
        ("yue", "\u{2801}一", "(en)bɹˈeɪ1l(yue)jˈa1t  jˈa1t"),
        (
            "yue",
            "cat \u{2801}一",
            "(en)kˈa1t bɹˈeɪ1l(yue)jˈa1t  jˈa1t",
        ),
        ("cmn", "\u{2801}é", "(en)bɹˈeɪ5l(cmn)jˈi5 ˈo-ɜ"),
    ]);
}

#[test]
fn a_lone_combining_mark_handed_to_another_voice_is_named_after_its_script() {
    check(&[
        ("en", "\u{94d}", "hˈɪndi(hi)həlˈʌnt(en)"),
        ("kn", "\u{951}", "(en)hˈɪndi(kn)ʊdˈaːt"),
        ("kn", "ಕ\u{951}ಕ", "kˈɐ (en)hˈɪndi(kn)ʊdˈaːt kˈɐ"),
        ("ml", "ക\u{9bc}", "kˈɐ (en)bɛŋɡˈɑːli(ml)bˈindu"),
    ]);
}

#[test]
fn a_word_handed_to_another_voice_is_not_cut_again() {
    check(&[
        ("en", "\u{2801}त", "(hi)tˈʌ(en)"),
        ("bg", "\u{2801}α", "(el)ˈa(bg)"),
    ]);
}
