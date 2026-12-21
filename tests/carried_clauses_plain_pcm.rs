// `set_carried_clauses` skips the audio of the clauses a render already made, in every plain
// PCM path: buffered, streaming, streaming with events, and streaming several inputs.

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

fn streamed_texts(e: &EspeakNg) -> usize {
    let mut total = 0;
    e.synth_streaming_texts(&[TEXT], |chunk, _| {
        total += chunk.len();
        false
    })
    .expect("stream");
    total
}

fn streamed_inputs(e: &EspeakNg) -> usize {
    let mut total = 0;
    e.synth_streaming_inputs_with_events([TEXT], |chunk, _, _| {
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
    assert_eq!(streamed_texts(&engine(0)), buffered);
    assert_eq!(streamed_inputs(&engine(0)), buffered);
}

#[test]
fn a_carried_clause_is_not_rendered_again() {
    let full = engine(0).synth(TEXT).expect("synth").0.len();
    let events = streamed_with_events(&engine(1));
    assert!(events < full);
    assert_eq!(streamed(&engine(1)), events);
    assert_eq!(streamed_texts(&engine(1)), events);
    assert_eq!(streamed_inputs(&engine(1)), events);
    assert!(engine(1).synth(TEXT).expect("synth").0.len() < full);
}

#[test]
fn several_ssml_inputs_skip_the_carried_clause() {
    let ssml = |clauses| {
        let mut e = engine(clauses);
        e.set_markup(true);
        e
    };
    let full = streamed_texts(&ssml(0));
    let rest = streamed_texts(&ssml(1));
    assert!(rest > 0 && rest < full);
    assert_eq!(rest, ssml(1).synth(TEXT).expect("synth").0.len());
}
