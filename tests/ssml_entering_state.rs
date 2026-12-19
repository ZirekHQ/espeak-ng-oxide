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
