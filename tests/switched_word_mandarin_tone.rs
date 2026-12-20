// C `CalcPitches_Tone` reads an English word's tones in a tone voice from the voice's table, not
// the English one (`yue` guards the non-Mandarin path). Values: PCM byte count and FNV-1a 64
// hash from C f0fb11a8 `espeak-ng -v <voice> -w out.wav`.

#[path = "common/fnv.rs"]
mod fnv;
#[path = "common/wav.rs"]
mod wav;

const WAV_CASES: &[(&str, &str, usize, u64)] = &[
    ("cmn", "[[_^_en a]]", 19010, 0xfeb4_14a4_406e_0fd9),
    ("cmn", "cat", 26312, 0x799a_1990_9762_c7ba),
    ("cmn", "a b c", 34954, 0x251d_c144_5ce5_ce4d),
    ("zh", "cat", 26312, 0x799a_1990_9762_c7ba),
    ("cmn-Latn-pinyin", "ana ana", 34356, 0x514b_e63a_c144_d6cf),
    ("cmn", "你好 hello 你好", 67496, 0x7ce3_668e_d638_b1cc),
    ("yue", "cat", 27750, 0xe588_ed44_68bb_1874),
];

#[test]
fn an_english_word_in_mandarin_takes_the_voice_tone_without_an_extra_vowel() {
    let bad: Vec<String> = WAV_CASES
        .iter()
        .filter_map(|&(voice, input, len, hash)| {
            let got = wav::wav_samples(&["-v", voice], &["--", input]);
            let got = (got.len(), fnv::fnv1a(&got));
            (got != (len, hash))
                .then(|| format!("{voice} {input:?}: {got:?}, C ({len}, {hash:#x})"))
        })
        .collect();
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}
