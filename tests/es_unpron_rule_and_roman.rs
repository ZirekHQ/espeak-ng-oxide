// A `$unpron` rule only serves the unpronounceable test: when the word is
// translated, the rule's phonemes are used and the word goes on (`xilófono`).
// Spanish also reads Roman numerals, as a number.
//
// Values from C espeak-ng master (f0fb11a8).

mod repo_data;

use espeak_ng::Translator;

fn es() -> Option<Translator> {
    repo_data::load(|dir| Translator::new("es", Some(dir)))
}

#[test]
fn word_initial_x_continues_the_word() {
    let Some(t) = es() else { return };
    for (word, ipa) in [
        ("xilófono", "silˈofono"),
        ("xanadu", "sanˈaðu"),
        ("xiao", "sjˈao"),
    ] {
        assert_eq!(t.text_to_ipa(word).unwrap(), ipa, "{word}");
    }
}

#[test]
fn roman_numerals_read_as_numbers() {
    let Some(t) = es() else { return };
    for (text, ipa) in [
        ("xi", "ˈonθe"),
        ("siglo XX", "sˈiɣlo βˈeɪnte"),
        ("Juan XXIII", "xwˈan bˌeɪntitɾˈes"),
    ] {
        assert_eq!(t.text_to_ipa(text).unwrap(), ipa, "{text}");
    }
}

// C turns the spelling test off in a language without a case of its own in
// `SelectTranslator`, and only Spanish asks its rules, not its relatives.
#[test]
fn a_consonant_cluster_is_spelled_only_where_c_tests_it() {
    for (voice, text, ipa) in [
        ("es", "psd", "pˌeˌeseðˈe"),
        ("an", "tres gran flor", "tɾˈes ɣɾˈam flˈoɾ"),
        ("ca", "tres gran flor", "tɾˈɛz ɣɾˈaɱ flˈɔ"),
        ("ia", "tres gran flor", "trˈes ɡrˈan flˈor"),
        ("pap", "tres gran flor", "trˈes ɡrˈaŋ flˈor"),
        ("lij", "ch’o", "kˈu"),
        ("lij", "psd", "pzd"),
        ("ab", "psd", "(en)pˈiː ˈɛs dˈiː(ab)"),
        ("crh", "psd", "psd"),
        ("haw", "kt", "kt"),
        ("kaa", "ch", "tʃ"),
        ("lb", "sst", "st"),
        ("mto", "psd", "pʰ s dˈe"),
        ("nci", "ch", "tʃ"),
        ("qdb", "sst", "ssʔ"),
        ("sjn", "ch", "χ"),
        ("tk", "psd", "pθθ"),
        ("lfn", "psd", "pˌeˌesdˈe"),
    ] {
        let Some(t) = repo_data::load(|dir| Translator::new(voice, Some(dir))) else {
            return;
        };
        assert_eq!(t.text_to_ipa(text).unwrap(), ipa, "{voice} {text}");
    }
}

#[test]
fn an_apostrophe_after_a_spelled_letter_ends_the_vowel_search() {
    for (voice, text, ipa) in [
        ("an", "ch'o", "θˌeˈatʃeˈo"),
        ("ia", "st'a", "ˌestˈeˈa"),
        ("pap", "dh'a", "dˌehˈaʔˈa"),
        ("cs", "ch'o", "tsˈeːhˌaːˈo"),
        ("fi", "st'a", "ˈæstˌeːˈa"),
        ("gd", "st'a", "ˌɛstˈiːˈa"),
        ("ru", "вз'а", "vˌɛzˈɛˈɑ"),
        ("ga", "ch'o", "sˌiːˈeɪtʃˈɔ"),
        ("ga", "b'fhearr", "bˈar"),
    ] {
        let Some(t) = repo_data::load(|dir| Translator::new(voice, Some(dir))) else {
            return;
        };
        assert_eq!(t.text_to_ipa(text).unwrap(), ipa, "{voice} {text}");
    }
}
