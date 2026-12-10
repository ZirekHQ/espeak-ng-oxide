// Checked reads in the small translate and synthesis modules must keep C's output:
// `LookupAccentedLetter` letters, Mandarin tone sandhi, `LookupNum2` ordinals and
// `NUM_SINGLE_STRESS`, dotted abbreviations, `LoadVoice` tunes, and `SetSpeed` above
// 350 words per minute. Expected values come from `espeak-ng -q -x|--ipa <options> <text>`
// and `espeak-ng <options> -w out.wav <text>` (sample count and FNV-1a 64 hash of the
// PCM bytes), C f0fb11a8.

#[path = "common/spoken.rs"]
mod spoken;

use spoken::assert_spoken;

/// (options, input, `-x`, `--ipa`, samples, PCM hash)
type Case = (
    &'static [&'static str],
    &'static str,
    &'static str,
    &'static str,
    usize,
    u64,
);

const CASES: [Case; 9] = [
    (
        &["-v", "en"],
        "é æ ɐ ʃ",
        ",i:_|a#kj'u:t_| ,eI'i: t'3:nd_|'eI 'ES",
        "ˌiːɐkjˈuːt ˌeɪˈiː tˈɜːndˈeɪ ˈɛʃ",
        36049,
        0x1b99ea6c99958378,
    ),
    (
        &["-v", "cmn"],
        "你好吗 妈妈 一个",
        "ni35X'Au21_| mA44_| mA55mA22_| ji35ko-33_|",
        "niɜχˈɑu2 mɑ4 mɑ5mɑ2 jiɜko-ɜ",
        33996,
        0x9d5cd5f6763f1854,
    ),
    (
        &["-v", "en"],
        "the 21st and 101st",
        "D@ tw'Enti f'3:st_:_: and w'0nh'VndrI2d@n f'3:st",
        "ðə twˈɛnti fˈɜːst and wˈɒnhˈʌndɹɪdən fˈɜːst",
        57166,
        0xda5a046842ea85b6,
    ),
    (
        &["-v", "es"],
        "el 21º piso",
        "el Bix,Esim,op**im'E**o p'iso",
        "el βixˌɛsimˌopɾimˈɛɾo pˈiso",
        37443,
        0x4a263441f5d7fe2b,
    ),
    (
        &["-v", "hu"],
        "21 32",
        "h'usonEJ h'AR2mintskEt:Y:",
        "hˈusonɛɟ hˈɑrmintskɛtːøː",
        38874,
        0x66212220f003d332,
    ),
    (
        &["-v", "en"],
        "U.S.A. is big",
        "j,u:,Es'eI Iz b'Ig",
        "jˌuːˌɛsˈeɪ ɪz bˈɪɡ",
        26034,
        0x898e67de2f87d782,
    ),
    (
        &["-v", "da"],
        "hej. hvad hedder du?",
        "h'?Aj v'?& h'?eD?V_! du",
        "hˈ?ɑj ʋˈa hˈʔeðʔʌ du",
        25171,
        0x7274e35a2af25aaa,
    ),
    (
        &["-v", "en", "-s", "400"],
        "speed test words",
        "sp'i:d t'Est w'3:dz",
        "spˈiːd tˈɛst wˈɜːdz",
        12611,
        0xb94f1cf63768c113,
    ),
    (
        &["-v", "en", "-s", "360"],
        "speed test words",
        "sp'i:d t'Est w'3:dz",
        "spˈiːd tˈɛst wˈɜːdz",
        13510,
        0xa9826da894cf7dfa,
    ),
];

#[test]
fn small_modules_speak_as_c_after_checked_reads() {
    let cases = CASES.map(|(options, input, x, ipa, samples, hash)| {
        (options.to_vec(), input, (x, ipa, 2 * samples, hash))
    });
    assert_spoken((&[], &["--"]), cases);
}
