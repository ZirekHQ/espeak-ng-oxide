// `set_carried_clauses` skips the audio of the clauses a render already made, in every plain
// PCM path: buffered, streaming, and streaming with events.

use std::path::Path;

use espeak_ng::synthesize::cgen::Resumed;
use espeak_ng::EspeakNg;

const TEXT: &str = "One. Two.";

fn engine(clauses: usize) -> EspeakNg {
    let mut e = EspeakNg::with_data_dir("en", Path::new("espeak-ng-data")).expect("en engine");
    e.set_carried_clauses(Resumed {
        clauses,
        samples: 0,
        ..Resumed::default()
    });
    e
}

fn streamed(e: &EspeakNg) -> usize {
    let mut total = 0;
    e.synth_streaming(TEXT, |chunk, _| {
        total += chunk.len();
        false
    })
    .expect("stream");
    total
}

fn streamed_with_events(e: &EspeakNg) -> usize {
    let mut total = 0;
    e.synth_streaming_with_events(TEXT, |chunk, _, _| {
        total += chunk.len();
        false
    })
    .expect("stream");
    total
}

#[test]
fn no_carried_clause_renders_every_clause() {
    let buffered = engine(0).synth(TEXT).expect("synth").0.len();
    assert_eq!(streamed(&engine(0)), buffered);
    assert_eq!(streamed_with_events(&engine(0)), buffered);
}

#[test]
fn a_carried_clause_is_not_rendered_again() {
    let full = engine(0).synth(TEXT).expect("synth").0.len();
    let events = streamed_with_events(&engine(1));
    assert!(events < full);
    assert_eq!(streamed(&engine(1)), events);
    assert!(engine(1).synth(TEXT).expect("synth").0.len() < full);
}
