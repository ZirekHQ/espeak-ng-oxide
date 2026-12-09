// A voice file's `dictrules` takes condition numbers 0-31 (C `LoadVoice`
// `V_DICTRULES`); larger numbers are rejected, and never wrap onto a lower bit.

use espeak_ng::voices::load_voice_file;

#[path = "common/scratch.rs"]
mod scratch;

use scratch::Scratch;

fn dict_rules(line: &str) -> Vec<u8> {
    let dir = Scratch::new();
    let path = dir.join("v");
    std::fs::write(&path, format!("name v\nlanguage en\n{line}\n")).expect("write voice");
    load_voice_file(&path).expect("load voice").dict_rules
}

#[test]
fn numbers_up_to_31_are_kept() {
    assert_eq!(dict_rules("dictrules 0 1 31"), vec![0, 1, 31]);
}

#[test]
fn numbers_from_32_are_dropped() {
    assert_eq!(dict_rules("dictrules 32"), Vec::<u8>::new());
    assert_eq!(dict_rules("dictrules 255 2 256"), vec![2]);
}
