//! The state a stdin line enters with: the voice and the tone flags. C keeps `option_tone_flags`,
//! a process-wide global, across `espeak_Synth` calls.

use std::path::Path;

use espeak_ng::translate::ssml_driver::{Entering, SsmlSettings};
use espeak_ng::Translator;

fn mnemonics(text: &str, entering: &Entering) -> String {
    let translator = Translator::new("en", Some(Path::new("espeak-ng-data"))).expect("translator");
    let doc = translator
        .translate_ssml_continuing(text, SsmlSettings::default(), &|_| None, None, entering)
        .expect("translate");
    doc.mnemonic_lines(translator.options.ipa_separator, translator.options.ipa_tie)
        .expect("-x")
        .join("\n")
        .trim()
        .to_string()
}

#[test]
fn tone_flags_from_the_previous_line_turn_on_caps_emphasis() {
    let plain = mnemonics(
        "HELLO there",
        &Entering {
            voice: Some("en".into()),
            tone_flags: None,
        },
    );
    let carried = mnemonics(
        "HELLO there",
        &Entering {
            voice: Some("en".into()),
            tone_flags: Some(0x100),
        },
    );
    assert!(!plain.contains("_!"), "{plain}");
    assert!(carried.contains("_!"), "{carried}");
}

fn entering(voice: Option<&str>, tone_flags: Option<i32>) -> Entering {
    Entering {
        voice: voice.map(Into::into),
        tone_flags,
    }
}

/// Phonemes from C `f0fb11a8` through `espeak_Synth`: a call that leaves its `<voice>` open, then
/// `espeak_SetParameter(espeakINTONATION)`, then the text.
#[test]
fn carried_tone_flags_give_the_caps_emphasis_c_gives() {
    let rows = [
        (None, 0, "h@l'oU D'e@"),
        (None, 0x100, "_!h@l'oU D'e@"),
        (Some("pl"), 0, "x'EllO t'ERE"),
        (Some("pl"), 0x100, "_!x'EllO t'ERE"),
        (Some("fr"), 0, "El'o (en)D'e@(fr)"),
        (Some("fr"), 0x100, "_!El'o (en)D'e@(fr)"),
    ];
    for (voice, flags, want) in rows {
        let id = voice.map(file_of);
        let got = mnemonics("HELLO there", &entering(id.as_deref(), Some(flags)));
        assert_eq!(got, want, "{voice:?} {flags:#x}");
    }
}

/// A `<voice>` whose file has an `intonation` keyword (`pl`) replaces the carried flags, and one
/// without (`fr`) keeps them.  Phonemes from C `f0fb11a8`.
#[test]
fn a_voice_in_the_text_replaces_carried_tone_flags_only_with_a_keyword() {
    let caps = entering(None, Some(0x100));
    assert_eq!(
        mnemonics(
            r#"HELLO there <voice name="pl">HELLO tak</voice> HELLO there"#,
            &caps
        ),
        "_!h@l'oU D'e@\nx'EllO t'ak\nh@l'oU D'e@"
    );
    assert_eq!(
        mnemonics(
            r#"HELLO there <voice name="fr">HELLO tak</voice> HELLO there"#,
            &caps
        ),
        "_!h@l'oU D'e@\n_!El'o t'ak\n_!h@l'oU D'e@"
    );
}

#[test]
fn carried_state_reaches_the_next_call_unchanged() {
    let translator = Translator::new("en", Some(Path::new("espeak-ng-data"))).expect("translator");
    let pl = file_of("pl");
    let cases = [
        (entering(None, Some(0x100)), false),
        (entering(Some(&pl), Some(0x100)), true),
    ];
    for (state, switched) in cases {
        let doc = translator
            .translate_ssml_continuing(
                "HELLO there",
                SsmlSettings::default(),
                &|_| None,
                None,
                &state,
            )
            .expect("translate");
        assert_eq!(doc.has_voice_switch(), switched, "{state:?}");
        assert_eq!(doc.ending(), state);
    }
}

/// The id a `<voice>` of this language leaves as the ending voice.
fn file_of(language: &str) -> String {
    let translator = Translator::new("en", Some(Path::new("espeak-ng-data"))).expect("translator");
    translator
        .translate_ssml(
            &format!(r#"<speak><voice name="{language}">tak."#),
            SsmlSettings::default(),
        )
        .expect("translate")
        .ending_voice()
        .expect("a selected voice")
        .to_string()
}
