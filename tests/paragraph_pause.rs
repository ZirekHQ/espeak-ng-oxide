// Blank lines in plain text: C f0fb11a8's `ReadClause` ends the clause with CLAUSE_PARAGRAPH.
// Expected values come from `espeak-ng -q -x|--ipa`, the PCM bytes of `espeak-ng -w` and the
// events of the C library asked for the end pause.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

use espeak_ng::{EspeakNg, EventKind};

#[path = "common/fnv.rs"]
mod fnv;

use fnv::fnv1a;

fn cli(voice: &str, args: &[&OsStr]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_espeak-ng-rs"))
        .env("ESPEAK_DATA_PATH", env!("CARGO_MANIFEST_DIR"))
        .arg(concat!("--path=", env!("CARGO_MANIFEST_DIR")))
        .args(["-v", voice])
        .args(args)
        .output()
        .expect("run");
    assert!(out.status.success(), "{args:?}");
    out
}

fn text(voice: &str, flag: &str, input: &str) -> String {
    let out = cli(voice, &["-q", flag, "--", input].map(OsStr::new));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn pcm_hash(voice: &str, input: &str) -> u64 {
    let name = format!(
        "paragraph_pause_{}_{:x}.wav",
        std::process::id(),
        fnv1a(input.as_bytes())
    );
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{voice}_{name}"));
    cli(
        voice,
        &[
            OsStr::new("-w"),
            path.as_os_str(),
            "--".as_ref(),
            input.as_ref(),
        ],
    );
    let bytes = std::fs::read(&path).expect("wav");
    let _ = std::fs::remove_file(&path);
    fnv1a(&bytes[44..])
}

fn engine(voice: &str) -> EspeakNg {
    EspeakNg::builder()
        .voice(voice)
        .data_dir(Path::new("espeak-ng-data"))
        .build()
        .expect("engine")
}

/// Text positions of the phoneme events.
fn phoneme_positions(input: &str) -> Vec<usize> {
    let mut engine = engine("en");
    engine.set_phoneme_events(true, false);
    let (_, _, events) = engine.synth_with_events(input).expect("synthesis");
    let phonemes = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Phoneme(_)));
    phonemes.map(|ev| ev.text_position as usize).collect()
}

/// Word and end events as `type:text position:length:sample`, then the sample total.
fn events(voice: &str, input: &str) -> String {
    let (pcm, _rate, events) = engine(voice).synth_with_events(input).expect("synthesis");
    let mut parts: Vec<String> = events
        .iter()
        .filter_map(|ev| match ev.kind {
            EventKind::Word(_) => Some(format!(
                "1:{}:{}:{}",
                ev.text_position, ev.length, ev.sample
            )),
            EventKind::End(_) => Some(format!(
                "5:{}:{}:{}",
                ev.text_position, ev.length, ev.sample
            )),
            _ => None,
        })
        .collect();
    parts.push(format!("samples={}", pcm.len()));
    parts.join(" ")
}

/// One expectation: voice, input, `-x` output, `--ipa` output and FNV-1a 64 of the PCM bytes.
type Case = (&'static str, &'static str, &'static str, &'static str, u64);

const CASES: &[Case] = &[
    (
        "en",
        "Hello\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xa60d_daec_94d0_d837,
    ),
    (
        "en",
        "Hello\n\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0x85b4_b0ad_9565_63c7,
    ),
    (
        "en",
        "Hello\n\n\n\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xbb39_7bc8_3836_b727,
    ),
    (
        "en",
        "Hello \n \n world",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xa60d_daec_94d0_d837,
    ),
    (
        "en",
        "Hello\r\n\r\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xa60d_daec_94d0_d837,
    ),
    (
        "en",
        "Hello.\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xa60d_daec_94d0_d837,
    ),
    (
        "en",
        "Hello?\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xe92b_9222_2b70_f55f,
    ),
    (
        "en",
        "Hello!\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xd31f_0efe_8abf_ceca,
    ),
    (
        "en",
        "Hello,\n\nworld",
        "h@l'oU\nw'3:ld",
        "həlˈəʊ\nwˈɜːld",
        0xa60d_daec_94d0_d837,
    ),
    (
        "en",
        "one\n\ntwo\n\nthree",
        "w'0n\nt'u:\nTr'i:",
        "wˈɒn\ntˈuː\nθɹˈiː",
        0xa766_0bf6_0912_8db5,
    ),
    ("en", "Hello\n\n", "h@l'oU", "həlˈəʊ", 0xffde_1410_317d_808e),
    ("en", "\n\nHello", "h@l'oU", "həlˈəʊ", 0x1ef2_c749_bdcb_d25e),
    (
        "en",
        "Mr.\n\nSmith",
        "m'Ist3\nsm'IT",
        "mˈɪstə\nsmˈɪθ",
        0xf662_e1bc_273c_791c,
    ),
    (
        "de",
        "Hallo\n\nWelt",
        "h'alo:\nv'Elt",
        "hˈaloː\nvˈɛlt",
        0x29e4_2bbb_4e5f_954b,
    ),
    (
        "cmn",
        "你好\n\n世界",
        "ni35X'Au214_|\ns.'i.51_| tS;'iE51_|",
        "niɜχˈɑu2\ns.ˈi.5 tɕˈiɛ5",
        0xc70c_7df3_5730_b180,
    ),
    (
        "ar",
        "مرحبا؟\n\nعالم",
        "mRHb'a:\nA'a:lam",
        "mrħbˈaː\nʕˈaːlam",
        0x3161_8376_687a_e320,
    ),
];

#[test]
fn blank_lines_end_clauses_as_in_c() {
    for &(voice, input, x, ipa, _) in CASES {
        assert_eq!(text(voice, "-x", input), x, "{voice} {input:?} -x");
        assert_eq!(text(voice, "--ipa", input), ipa, "{voice} {input:?} --ipa");
    }
}

/// Inputs whose paragraphs must not translate apart: voice, flag, input and C's output.
const WHOLE: &[(&str, &str, &str, &str)] = &[
    ("en", "-x", ".\n\n(", ""),
    ("is", "-x", ".\n\n{\u{1}B", ""),
    ("el", "--ipa", "?\n\n\u{202f}--5", "pˈente"),
    (
        "fi",
        "-x",
        "w\n\n\u{2014}\u{ff09}0",
        "k'aksoisve:\n_:_:n'olla",
    ),
    ("sw", "--ipa", "t\n\n\u{2014}\u{a0}1", "tˈi\nmˈoɟa"),
];

#[test]
fn text_that_cannot_be_cut_matches_c() {
    for &(voice, flag, input, expected) in WHOLE {
        assert_eq!(
            text(voice, flag, input),
            expected,
            "{voice} {input:?} {flag}"
        );
    }
}

#[test]
fn a_dash_after_a_blank_line_starts_a_paragraph() {
    assert_eq!(text("en", "-x", "t\n\n-5"), "t'i:\nm'aIn@s f'aIv");
}

#[test]
fn blank_line_audio_matches_c() {
    for &(voice, input, _, _, hash) in CASES {
        assert_eq!(pcm_hash(voice, input), hash, "{voice} {input:?}");
    }
}

#[test]
fn blank_line_events_match_c() {
    let cases = [
        (
            "Hello\n\nworld",
            "1:1:5:0 5:7:0:20781 1:8:5:20781 5:12:0:36497 samples=36497",
        ),
        (
            "Hello?\n\nworld",
            "1:1:5:0 5:8:0:21716 1:9:5:21716 5:13:0:37433 samples=37433",
        ),
        (
            "one\n\n\ntwo",
            "1:1:3:0 5:6:0:23860 1:7:3:23860 5:9:0:37693 samples=37693",
        ),
        ("Hello\n\n", "1:1:5:0 5:7:0:20781 samples=20781"),
        (
            "\n\nHello",
            "5:2:0:11620 1:3:5:11620 5:7:0:27418 samples=27418",
        ),
        (
            "Hello\n\n.\n\nworld",
            "1:1:5:0 5:7:0:20781 5:10:0:20781 1:11:5:20781 5:15:0:36497 samples=36497",
        ),
        ("\u{a1}\n\u{1}\n\n", "5:2:0:4983 5:5:0:5137 samples=5137"),
    ];
    for (input, expected) in cases {
        assert_eq!(events("en", input), expected, "{input:?}");
    }
}

#[test]
fn blank_line_phoneme_events_match_c() {
    assert_eq!(
        phoneme_positions("Hello\n\nworld"),
        [1, 1, 1, 1, 7, 7, 8, 8, 8, 8, 14, 14]
    );
}
