// tests/phoneme_input_next_clause.rs
//
// `espeak_TextToPhonemes` with `option_phoneme_input` on, one `[...]` per clause. C
// `TranslateWord2` gives a stress code to the next vowel of its word only, and sets a lengthener
// on the phoneme before it, which may end the previous word. Values from the C oracle f0fb11a8.

use espeak_ng::translate::readclause::ReaderCarry;
use espeak_ng::{PhonemeTrace, Translator};
mod repo_data;

fn clauses(translator: &Translator, text: &str) -> String {
    let format = PhonemeTrace {
        ipa: false,
        separator: None,
        tie: None,
    };
    let (mut rest, mut carry, mut out) = (text.to_owned(), ReaderCarry::default(), String::new());
    for _ in 0..20 {
        let step = translator
            .translate_next_clause(&rest, carry, format)
            .expect("clause");
        out.push_str(&format!("[{}]", step.phonemes.trim()));
        if step.consumed > rest.chars().count() {
            break;
        }
        rest = rest.chars().skip(step.consumed).collect();
        carry = step.carry;
    }
    out
}

#[test]
fn stress_and_lengtheners_follow_c_across_words() {
    let Some(mut translator) = repo_data::load(|dir| Translator::new("en", Some(dir))) else {
        return;
    };
    translator.set_phoneme_input(true);
    let rows = [
        ("[[see::]]", "[see::]"),
        ("see[[::]]", "[s'i::]"),
        ("see[[::", "[s'i::]"),
        ("[[::]]see", "[s'i:]"),
        (" see[[::\n", "[s'i::]"),
        ("x[[a", "['Eks a]"),
        ("ab[[a", "['ab a]"),
        ("[[,a", "[,a]"),
        ("[[,", "[]"),
        ("[[:", "[]"),
        ("[[::", "[]"),
        ("[[,::", "[]"),
        ("[[,:: x", "[x]"),
        ("[[a::", "[a:]"),
        ("[[a,", "[a]"),
        ("[[a, b", "[a b]"),
        ("x[[,", "['Eks]"),
        ("ab[[,", "['ab]"),
        ("[[,]] b", "[b'i:]"),
    ];
    let wrong: Vec<_> = rows
        .iter()
        .map(|&(text, want)| (text, want, clauses(&translator, text)))
        .filter(|(_, want, got)| want != got)
        .collect();
    assert!(wrong.is_empty(), "(text, C, port): {wrong:?}");
}
