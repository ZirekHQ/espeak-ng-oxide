// Checked reads in the small translate and synthesis modules must keep C's output:
// `LookupAccentedLetter` letters, Mandarin tone sandhi, `LookupNum2` ordinals and
// `NUM_SINGLE_STRESS`, dotted abbreviations, `LoadVoice` tunes and formants, `SetSpeed` above
// 350 words per minute, `DoSample2` noise samples, the Speech Player `klatt 6` noise, SSML
// `<voice>`, `<prosody>` and `<emphasis>` (`CalcPitches`), `GetTranslatedPhonemeString`
// IPA, `CalcPitches_Tone` for Vietnamese and Cantonese, `CalcLengths` stop and fricative
// clusters, and SSML `<break strength>`, `<say-as>` and `<audio>` fallback text
// (`ProcessSsmlTag`), `TranslateLetter` letters from other alphabets, the unstressed-vowel pass
// of `MakePhonemeList`, SSML voice switches (`SpeakNextClause`), question and exclamation
// tunes, Korean `intonation 2` and a raised pitch (`CalcPitches`, `SetPitchGradient`,
// `SetHeadIntonation`), the `announcer` echo (`WavegenSetEcho`), the `klatt`, `klatt2` and
// `klatt3` voices (`SetSynth_Klatt`, `frame_init`, `parwave`), and formant variants and a low
// pitch (`SetSynth`, `PeaksToHarmspect`, `Wavegen`). Expected values come from
// `espeak-ng -q -x|--ipa <options> <text>` and `espeak-ng <options> -w out.wav <text>`
// (sample count and FNV-1a 64 hash of the PCM bytes), C f0fb11a8.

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

const CASES: [Case; 34] = [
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
    (
        &["-v", "en+klatt6"],
        "she sells fish",
        "Si: s'Elz f'IS",
        "ʃiː sˈɛlz fˈɪʃ",
        25010,
        0x6e817a10122905ae,
    ),
    (
        &["-v", "en+adam"],
        "six thick fish",
        "s'Iks T'Ik f'IS",
        "sˈɪks θˈɪk fˈɪʃ",
        26765,
        0x7ad2184598c4766b,
    ),
    (
        &["-v", "en+m3"],
        "formant voice",
        "f'O@m@nt v'OIs",
        "fˈɔːmənt vˈɔɪs",
        24926,
        0x0d135c4759f81f4e,
    ),
    (
        &["-v", "en", "-m"],
        "<speak>this is <emphasis>very</emphasis> good</speak>",
        "DIs Iz_! v'Eri g'Ud",
        "ðɪs ɪz vˈɛɹi ɡˈʊd",
        28901,
        0xfb8dbaf09820f12a,
    ),
    (
        &["-v", "en", "-m"],
        "<speak>one <voice name=\"de\">zwei</voice> <prosody rate=\"150%\" pitch=\"+10%\">three</prosody></speak>",
        "w,0n\ntsv'aI\nTr'i:",
        "wˌɒn\ntsvˈaɪ\nθɹˈiː",
        27415,
        0x58283aaee499f8df,
    ),
    (
        &["-v", "en", "-m"],
        "<speak><prosody rate=\"1.5e0\">fast words</prosody></speak>",
        "f'aast w'3:dz",
        "fˈast wˈɜːdz",
        19549,
        0xa4e01273ba293eac,
    ),
    (
        &["-v", "vi"],
        "xin chào các bạn",
        "s'i1n_| tS'a:2w_| k,a:3c_| _b'a:6n_|",
        "sˈi1n tʃˈaː2w kˌaːɜc bˈaː6n",
        28109,
        0xfeb67b38f7a7885b,
    ),
    (
        &["-v", "yue"],
        "你好 我哋",
        "n'ei5_| h'ou2_| N'o5_| d'ei2_|",
        "nˈei5 hˈou2 ŋˈo5 dˈei2",
        24411,
        0x7fc81dec0d4c0ca5,
    ),
    (
        &["-v", "en"],
        "sixths splits strengths",
        "s'IksTs spl'Its str'ENTs",
        "sˈɪksθs splˈɪts stɹˈɛŋθs",
        39252,
        0x1a87c866d397cf21,
    ),
    (
        &["-v", "en", "-m"],
        "<speak>one<break strength=\"x-strong\"/>two<break strength=\"weak\"/>three</speak>",
        "w,0n\nt'u: Tr'i:",
        "wˌɒn\ntˈuː θɹˈiː",
        37227,
        0x0fb7780f6a1c6965,
    ),
    (
        &["-v", "en", "-m"],
        "<speak><say-as interpret-as=\"characters\">abc</say-as> <audio src=\"missing.wav\">fallback</audio></speak>",
        ",eI_|b,i:_|s'i:_!\nf'O:lbak",
        "ˌeɪbˌiːsˈiː\nfˈɔːlbak",
        30508,
        0x4b89c1a114c56e15,
    ),
    (
        &["-v", "en"],
        "Ω ж ש",
        "'oUmIg@_ Z'E: h'i:bru:Sin_",
        "ˈəʊmɪɡə ʒˈɛː hˈiːbɹuːʃin",
        33943,
        0x514e9b078bf57390,
    ),
    (
        &["-v", "en"],
        "the international organisation of unusual anniversaries",
        "DI2; ,Int3n'aS@-n@L ,O@ga#naIz'eIS@n 0v Vnj'u:Zu:@L ,anIv'3:s@riz",
        "ðɪ ˌɪntənˈaʃənəl ˌɔːɡɐnaɪzˈeɪʃən ɒv ʌnjˈuːʒuːəl ˌanɪvˈɜːsəɹiz",
        69444,
        0x15cbfbdc24c0149e,
    ),
    (
        &["-v", "en", "-m"],
        "<speak>one <voice name=\"fr\">deux trois</voice> four <voice name=\"de\">fünf</voice></speak>",
        "w,0n\nd'Y trw'a\nf'o@\nf'ynf",
        "wˌɒn\ndˈø tʁwˈa\nfˈɔː\nfˈʏnf",
        36414,
        0x848b123d667bebd2,
    ),
    (
        &["-v", "en"],
        "Is it raining? Yes!",
        "Iz It r'eInIN\nj'Es",
        "ɪz ɪt ɹˈeɪnɪŋ\njˈɛs",
        35889,
        0x142c461f81420650,
    ),
    (
        &["-v", "en"],
        "Are you coming tomorrow? Really!",
        "A@ ju: k'VmI2N t@m'0roU\nr'i@lI",
        "ɑː juː kˈʌmɪŋ təmˈɒɹəʊ\nɹˈiəlɪ",
        44384,
        0x8e8db68fedde9a3a,
    ),
    (
        &["-v", "en+announcer"],
        "Good evening, and welcome.",
        "g'Ud 'i:vnIN\nand w'ElkVm",
        "ɡˈʊd ˈiːvnɪŋ\nand wˈɛlkʌm",
        39992,
        0xe5226f406aecbc27,
    ),
    (
        &["-v", "ko"],
        "안녕하세요? 감사합니다.",
        "'annj@Nh,asej,o\ng'amsah,apnid,a",
        "ˈɐnnjʌŋhˌɐsejˌo\nɡˈɐmsɐhˌɐpnidˌɐ",
        57493,
        0x107f936706bb2149,
    ),
    (
        &["-v", "en", "-p", "90"],
        "A longer sentence, with three clauses, ends here.",
        "a# l'0Ng3 s'Ent@ns\nwID Tr'i: kl'O:zI2z\n'Endz h'i@3",
        "ɐ lˈɒŋɡə sˈɛntəns\nwɪð θɹˈiː klˈɔːzɪz\nˈɛndz hˈiə",
        70995,
        0xd95b1cdea3c816fe,
    ),
    (
        &["-v", "en+klatt"],
        "Seven bright fish swam home.",
        "s'Ev@n br'aIt f'IS sw'am h'oUm",
        "sˈɛvən bɹˈaɪt fˈɪʃ swˈam hˈəʊm",
        42270,
        0xdb5db46a76aa7e96,
    ),
    (
        &["-v", "en+klatt2"],
        "Seven bright fish swam home.",
        "s'Ev@n br'aIt f'IS sw'am h'oUm",
        "sˈɛvən bɹˈaɪt fˈɪʃ swˈam hˈəʊm",
        42270,
        0x5468752faf76adf1,
    ),
    (
        &["-v", "en+klatt3"],
        "Seven bright fish swam home.",
        "s'Ev@n br'aIt f'IS sw'am h'oUm",
        "sˈɛvən bɹˈaɪt fˈɪʃ swˈam hˈəʊm",
        42270,
        0x198de5cfdd5c4efb,
    ),
    (
        &["-v", "en+Annie"],
        "Seven bright fish swam home.",
        "s'Ev@n br'aIt f'IS sw'am h'oUm",
        "sˈɛvən bɹˈaɪt fˈɪʃ swˈam hˈəʊm",
        43634,
        0xe0655f94bb284d17,
    ),
    (
        &["-v", "en+Andy"],
        "Seven bright fish swam home.",
        "s'Ev@n br'aIt f'IS sw'am h'oUm",
        "sˈɛvən bɹˈaɪt fˈɪʃ swˈam hˈəʊm",
        45705,
        0xb96b6144349ab3fb,
    ),
    (
        &["-v", "en", "-p", "10"],
        "Low voices hum.",
        "l'oU v'OIsI2z h'Vm",
        "lˈəʊ vˈɔɪsɪz hˈʌm",
        28576,
        0xfd29c4a9e059de91,
    ),
];

#[test]
fn small_modules_speak_as_c_after_checked_reads() {
    let cases = CASES.map(|(options, input, x, ipa, samples, hash)| {
        (options.to_vec(), input, (x, ipa, 2 * samples, hash))
    });
    assert_spoken((&[], &["--"]), cases);
}
