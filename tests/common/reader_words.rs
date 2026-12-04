use std::path::Path;

use espeak_ng::translate::start::StartAt;
use espeak_ng::{EspeakNg, EventKind};

/// The position and length of every word event.
pub fn words(voice: &str, punct: Option<&str>, input: &str) -> Vec<(u32, u32)> {
    let data = Path::new("espeak-ng-data");
    let mut engine = EspeakNg::builder()
        .voice(voice)
        .data_dir(data)
        .build()
        .expect("engine");
    engine.set_punctuation_list(punct.map(|list| list.chars().collect()));
    let synthesis = engine
        .synth_clauses_from(input, &StartAt::Character(0), None)
        .expect("synth");
    synthesis
        .events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .map(|ev| (ev.text_position, ev.length))
        .collect()
}
