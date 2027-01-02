//! C ABI behaviour compared with the reference C library: every expected
//! string is what `tests/c/findings_probe.c` prints when linked against it.
#![cfg(target_os = "linux")]

mod common;

use common::*;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn probe() -> &'static PathBuf {
    static PROBE: OnceLock<PathBuf> = OnceLock::new();
    PROBE.get_or_init(|| {
        let dist = dist_dir();
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("findings_probe");
        let rpath = format!("-Wl,-rpath,{}", dist.display());
        let libdir = format!("-L{}", dist.display());
        let source = manifest_dir().join("tests/c/findings_probe.c");
        compile_c(&source, &out, &[&libdir, "-lespeak-ng", &rpath]);
        out
    })
}

fn run_in(data: &Path, args: &[&OsStr]) -> String {
    String::from_utf8_lossy(&run_bytes_in(data, args)).into_owned()
}

fn run_bytes_in(data: &Path, args: &[&OsStr]) -> Vec<u8> {
    let out = Command::new(probe())
        .args(args)
        .env("ESPEAK_DATA_PATH", data)
        .output()
        .expect("run probe");
    assert!(out.status.success(), "probe failed: {:?}", out.status);
    out.stdout
}

fn run(args: &[&str]) -> String {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run_in(&data_root(), &args)
}

#[track_caller]
fn assert_probe(args: &[&str], want: &str) {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    assert_eq!(run(args), want, "{args:?}");
}

// ---------------------------------------------------------------- voices

#[test]
fn current_voice_reports_a_selected_variant() {
    assert_probe(
        &["voice", "en+m3", "en+3", "en-us+f2", "gmw/en+m3", "de+12"],
        "set en+m3=0 id=gmw/en+m3 name=English (Great Britain) langs=2:en-gb,2:en, gender=1\n\
         set en+3=0 id=gmw/en+m3 name=English (Great Britain) langs=2:en-gb,2:en, gender=1\n\
         set en-us+f2=0 id=gmw/en-US+f2 name=English (America) langs=2:en-us,3:en, gender=2\n\
         set gmw/en+m3=0 id=gmw/en+m3 name=English (Great Britain) langs=2:en-gb,2:en, gender=1\n\
         set de+12=0 id=gmw/de+f2 name=German langs=5:de, gender=2\n",
    );
}

#[test]
fn current_voice_gender_changes_only_on_a_gender_line() {
    assert_probe(
        &[
            "gender",
            "fr+klatt",
            "en+nonexist",
            "en+m3",
            "en+nonexist",
            "fr+klatt",
            "en+f2",
            "fr+nonexist",
        ],
        "gender=0\ngender=0\ngender=0\ngender=1\ngender=1\ngender=1\ngender=2\ngender=2\n",
    );
}

// C cuts a voice file path at 59 bytes, so the expectation is its output for a
// short data directory.
#[test]
fn selecting_a_voice_file_without_a_gender_line_keeps_the_gender() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let file = format!("file:{}/lang/gmw/en", data_root().display());
    assert_eq!(
        run(&["gender", "fr", &file, "en+f2", &file]),
        "gender=0\ngender=0\ngender=0\ngender=2\ngender=2\n",
    );
}

// C writes trace lines to the unbuffered `stderr`, so they survive an abort.
#[test]
fn trace_lines_reach_stderr_before_an_abort() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let out = Command::new(probe())
        .args(["traceabort", "en", "hello world"])
        .env("ESPEAK_DATA_PATH", data_root())
        .output()
        .expect("run probe");
    assert!(!out.status.success(), "the probe aborts");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("h@l'oU"), "no trace lines on stderr: {err:?}");
}

// ------------------------------------------------------ SetVoiceByProperties

#[test]
fn properties_rank_voices_by_gender_age_and_variant_like_c() {
    let cases: [([&str; 5], &str); 12] = [
        (
            ["-", "en", "0", "0", "0"],
            "status=0 English (Great Britain)|gmw/en|0|0\n",
        ),
        (
            ["-", "en", "1", "0", "0"],
            "status=0 English (Great Britain)|gmw/en|0|0\n",
        ),
        (
            ["-", "en", "2", "0", "0"],
            "status=0 English (Great Britain)|gmw/en+f2|2|0\n",
        ),
        (
            ["-", "en", "2", "0", "2"],
            "status=0 English (Great Britain)|gmw/en+f4|2|0\n",
        ),
        (
            ["-", "en", "0", "8", "0"],
            "status=0 English (Great Britain)|gmw/en+f2|2|0\n",
        ),
        (
            ["-", "en", "0", "70", "0"],
            "status=0 English (Great Britain)|gmw/en+m1|1|70\n",
        ),
        (
            ["-", "fr", "2", "0", "0"],
            "status=0 French (France)|roa/fr+f2|2|0\n",
        ),
        (
            ["-", "de", "2", "30", "3"],
            "status=0 German|gmw/de+f1|2|70\n",
        ),
        (
            ["en", "-", "2", "0", "0"],
            "status=0 English (Great Britain)|gmw/en+f2|2|0\n",
        ),
        (
            ["-", "en-us", "2", "0", "0"],
            "status=0 English (America)|gmw/en-US+f2|2|0\n",
        ),
        (
            ["-", "en-gb", "1", "0", "1"],
            "status=0 English (Great Britain)|gmw/en+m2|1|0\n",
        ),
        (["-", "zz", "0", "0", "0"], "status=2\n"),
    ];
    for (spec, want) in cases {
        let args = ["props", spec[0], spec[1], spec[2], spec[3], spec[4]];
        assert_probe(&args, want);
    }
}

#[test]
fn an_mbrola_identifier_keeps_mbrola_voices_among_the_candidates() {
    assert_probe(
        &["props", "english-mb-en1", "-", "1", "0", "0", "mb/mb-en1"],
        "status=0 english-mb-en1|mb/mb-en1|1|0\n",
    );
    assert_probe(
        &["props", "english-mb-en1", "-", "1", "0", "0"],
        "status=0 English (Great Britain)|gmw/en|0|0\n",
    );
}

// ------------------------------------------------------ TextToPhonemes

const WIDE_WANT: &str = "[w,0n] term=41014 next=6\n\
    [t'u:] term=480028 next=11\n\
    [Tr'i:] term=82028 next=18\n\
    [f'o@] term=90028 next=-1\n";

#[test]
fn phonemes_walk_every_clause_of_wide_character_text() {
    assert_probe(&["ttp", "en", "3", "0", "One, two. Three? Four"], WIDE_WANT);
}

// C measures 16-bit input with a byte `strlen` and reads nothing; the port walks
// the code units, so the expectation is C's wide-character output.
#[test]
fn phonemes_walk_every_clause_of_16_bit_text() {
    assert_probe(&["ttp", "en", "4", "0", "One, two. Three? Four"], WIDE_WANT);
}

fn assert_bytes(textmode: &str, text: &[u8], want: &str) {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let args = ["ttp", "en", textmode, "0"].map(OsStr::new);
    let args: Vec<&OsStr> = args.into_iter().chain([OsStr::from_bytes(text)]).collect();
    assert_eq!(run_in(&data_root(), &args), want);
}

#[test]
fn phonemes_resume_at_the_byte_after_each_8_bit_clause() {
    assert_bytes(
        "2",
        b"Caf\xe9, d\xe9j\xe0 vu. Next one. End",
        "[kaf'eI] term=41014 next=7\n\
         [d,eIZA: v'u:] term=480028 next=16\n\
         [n'Ekst w,0n] term=480028 next=26\n\
         ['End] term=90028 next=-1\n",
    );
}

#[test]
fn phonemes_resume_at_the_byte_after_a_clause_with_invalid_utf8() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let text = b"Caf\xe9, d\xc3\xa9j\xc3\xa0 vu. Next \xc3\xa9t\xc3\xa9. End";
    let args = ["ttp", "en", "0", "0"].map(OsStr::new);
    let args: Vec<&OsStr> = args.into_iter().chain([OsStr::from_bytes(text)]).collect();
    let got = run_in(&data_root(), &args);
    let offsets: Vec<&str> = got.lines().filter_map(|l| l.rsplit('=').next()).collect();
    assert_eq!(offsets, ["7", "18", "30", "-1"], "{got}");
}

#[test]
fn phonemes_end_clauses_where_the_engine_does() {
    assert_probe(
        &[
            "ttp",
            "en",
            "1",
            "0",
            "Dr. Smith came. Wait... what? Yes!\nNew line, here (done).",
        ],
        "[d'0kt3] term=480028 next=5\n\
         [sm'IT k'eIm] term=480028 next=17\n\
         [w'eIt] term=24901e next=25\n\
         [w,0t] term=82028 next=31\n\
         [j'Es] term=8302d next=36\n\
         [nj'u: l'aIn] term=41014 next=46\n\
         [h'i@3_:_: d'Vn] term=480028 next=-1\n",
    );
}

#[test]
fn phonemes_follow_a_voice_change_inside_a_run() {
    assert_probe(
        &[
            "ttp",
            "en",
            "1",
            "0",
            "One two. Three four. Five six.",
            "1",
            "de",
        ],
        "[w'0n t'u:] term=480028 next=10\n\
         [tr'e: f'u:r] term=480028 next=22\n\
         [f'i:v@ z'Iks] term=480028 next=-1\n",
    );
}

#[test]
fn phonemes_follow_a_word_gap_change_inside_a_run() {
    assert_probe(
        &[
            "ttp",
            "en",
            "1",
            "0",
            "One, two. Three, four. Five, six.",
            "1",
            "param:7:20",
        ],
        "[w,0n] term=41014 next=6\n\
         [t'u:_] term=480028 next=11\n\
         [Tr'i:_] term=41014 next=18\n\
         [f'o@_] term=480028 next=24\n\
         [f'aIv_] term=41014 next=30\n\
         [s'Iks_] term=480028 next=-1\n",
    );
}

#[test]
fn phonemes_read_double_brackets_as_the_last_synth_asked() {
    assert_probe(
        &["switched", "en", "[[ma]] say [[k]]", "0x101", "0x1"],
        "[_:_:m'A:_:_: s'eI_:_: k'eI]\n[ma s'eI k]\n[_:_:m'A:_:_: s'eI_:_: k'eI]\n",
    );
}

/// `espeak_TextToPhonemes` and `espeak_Synth` share C's `word_phonemes`.
#[test]
fn phonemes_repeat_the_last_word_of_an_earlier_call() {
    assert_probe(
        &["switched", "en", "[[_^_zz]]", "0x100", "0x101", "0x100"],
        "[_:_:z,Edz'Ed]\n['eI]\n['eI]\n['eI]\n",
    );
    assert_probe(
        &["switched", "en", "cat [[_^_zz]] dog", "0x100"],
        "[k'at_:_: z,Edz'Ed_:_: d'0g]\n[k'at k'at d'0g]\n",
    );
}

// ------------------------------------------------------------ Synth_Mark

const SPEAK_FLAGS: &str = "0x1011";

#[test]
fn synth_mark_starts_at_the_mark_element_not_a_matching_attribute() {
    assert_probe(
        &["mark", "en", SPEAK_FLAGS, "m", "<speak><voice name=\"m\">Hello.</voice> One two. <mark name='m'/> Three four. <mark name=\"b\"/> Five.</speak>"],
        "ev 1 pos=65 len=5 sample=0 num=4\n\
         ev 1 pos=71 len=5 sample=4955 num=5\n\
         ev 5 pos=94 len=0 sample=19483 num=2\n\
         ev 2 pos=95 len=0 sample=19483 num=3\n\
         ev 1 pos=95 len=3 sample=19483 num=6\n\
         ev 5 pos=105 len=0 sample=35503 num=3\n\
         ev 5 pos=106 len=0 sample=35657 num=3\n\
         result=0 samples=35657\n",
    );
}

#[test]
fn synth_mark_speaks_nothing_when_the_mark_is_absent() {
    assert_probe(
        &[
            "mark",
            "en",
            SPEAK_FLAGS,
            "de",
            "<speak><voice name=\"de\">Hallo.</voice> One two.</speak>",
        ],
        "result=0 samples=0\n",
    );
}

#[test]
fn synth_mark_inside_a_voice_element_reads_the_markup_before_it() {
    assert_probe(
        &["mark", "en", SPEAK_FLAGS, "m", "<speak><voice name=\"de\">Hallo <mark name=\"m\"/> Welt.</voice> One two three.</speak>"],
        "ev 1 pos=48 len=5 sample=0 num=2\n\
         ev 5 pos=62 len=0 sample=14988 num=1\n\
         ev 2 pos=63 len=0 sample=14988 num=2\n\
         ev 1 pos=63 len=2 sample=14988 num=3\n\
         ev 1 pos=66 len=3 sample=19790 num=4\n\
         ev 1 pos=70 len=5 sample=24399 num=5\n\
         ev 5 pos=82 len=0 sample=37868 num=2\n\
         ev 5 pos=83 len=0 sample=38022 num=2\n\
         result=0 samples=38022\n",
    );
}

// -------------------------------------------------------- start position

#[test]
fn a_start_position_inside_a_tag_leaves_the_markup_whole() {
    assert_probe(
        &[
            "synth",
            "en",
            SPEAK_FLAGS,
            "12",
            "1",
            "<speak><prosody rate=\"x-slow\">one two</prosody> three four. five six.</speak>",
        ],
        "ev 1 pos=31 len=3 sample=0 num=2\n\
         ev 1 pos=35 len=3 sample=8447 num=3\n\
         ev 1 pos=49 len=5 sample=15829 num=4\n\
         ev 1 pos=55 len=4 sample=20815 num=5\n\
         ev 1 pos=60 len=1 sample=26065 num=6\n\
         ev 1 pos=66 len=3 sample=32834 num=7\n\
         ev 5 pos=76 len=0 sample=48188 num=1\n\
         ev 5 pos=77 len=0 sample=48342 num=1\n\
         samples=48342\n",
    );
}

#[test]
fn a_start_position_past_the_end_speaks_nothing() {
    assert_probe(
        &["synth", "en", "0x1001", "100", "1", "One two. Three four."],
        "samples=0\n",
    );
}

#[test]
fn a_character_position_starts_at_the_next_word_and_keeps_text_positions() {
    assert_probe(
        &[
            "synth",
            "en",
            "0x1001",
            "10",
            "1",
            "one two three four five. six.",
        ],
        "ev 1 pos=15 len=4 sample=0 num=4\n\
         ev 1 pos=20 len=4 sample=5186 num=5\n\
         ev 1 pos=25 len=1 sample=11964 num=6\n\
         ev 5 pos=29 len=0 sample=27319 num=1\n\
         samples=27319\n",
    );
}

#[test]
fn a_word_position_starts_at_that_word_of_the_text() {
    assert_probe(
        &[
            "synth",
            "en",
            "0x1001",
            "3",
            "2",
            "Alpha bravo, charlie delta. Echo foxtrot.",
        ],
        "ev 1 pos=14 len=7 sample=0 num=3\n\
         ev 1 pos=22 len=5 sample=7193 num=4\n\
         ev 5 pos=28 len=0 sample=22916 num=1\n\
         ev 2 pos=29 len=0 sample=22916 num=2\n\
         ev 1 pos=29 len=4 sample=22916 num=5\n\
         ev 1 pos=34 len=7 sample=28942 num=6\n\
         ev 5 pos=41 len=0 sample=48659 num=2\n\
         samples=48659\n",
    );
}

#[test]
fn a_word_position_counts_a_number_as_one_word_and_keeps_the_next_pause() {
    assert_probe(
        &[
            "synth",
            "en",
            "0x1001",
            "3",
            "2",
            "Numbers 123 and 4567 here.",
        ],
        "ev 2 pos=13 len=0 sample=2424 num=1\n\
         ev 1 pos=13 len=3 sample=2424 num=1\n\
         ev 1 pos=17 len=4 sample=6942 num=2\n\
         ev 1 pos=18 len=4 sample=12134 num=3\n\
         ev 1 pos=18 len=4 sample=22256 num=4\n\
         ev 1 pos=18 len=4 sample=39879 num=5\n\
         ev 1 pos=18 len=4 sample=48948 num=6\n\
         ev 1 pos=22 len=4 sample=57300 num=7\n\
         ev 5 pos=26 len=0 sample=71343 num=1\n\
         samples=71343\n",
    );
}

#[test]
fn a_sentence_position_starts_at_that_sentence_of_the_text() {
    assert_probe(
        &[
            "synth",
            "en",
            "0x1001",
            "2",
            "3",
            "One two. Three four. Five six. Seven.",
        ],
        "ev 2 pos=10 len=0 sample=0 num=2\n\
         ev 1 pos=10 len=5 sample=0 num=3\n\
         ev 1 pos=16 len=4 sample=4955 num=4\n\
         ev 5 pos=21 len=0 sample=19483 num=2\n\
         ev 2 pos=22 len=0 sample=19483 num=3\n\
         ev 1 pos=22 len=4 sample=19483 num=5\n\
         ev 1 pos=27 len=3 sample=26211 num=6\n\
         ev 5 pos=31 len=0 sample=41550 num=3\n\
         ev 2 pos=32 len=0 sample=41550 num=4\n\
         ev 1 pos=32 len=5 sample=41550 num=7\n\
         ev 5 pos=37 len=0 sample=57863 num=4\n\
         samples=57863\n",
    );
}

// ------------------------------------------------------------ dictionary

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create dir");
    for entry in std::fs::read_dir(from).expect("read dir") {
        let entry = entry.expect("dir entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

/// A private data directory holding what compiling an English dictionary needs.
fn private_data(name: impl AsRef<Path>) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let data = data_root();
    for tree in ["lang", "voices"] {
        copy_tree(&data.join(tree), &dir.join(tree));
    }
    for file in ["phontab", "phonindex", "phondata", "intonations", "en_dict"] {
        std::fs::copy(data.join(file), dir.join(file)).expect("copy data file");
    }
    std::fs::create_dir_all(dir.join("src")).expect("source dir");
    dir
}

fn compile(data: &Path, voice: &str, prefix: &str, dictionary: &str) -> String {
    run_in(
        data,
        &["compile", voice, prefix, dictionary].map(OsStr::new),
    )
}

#[test]
fn a_voice_file_gender_line_sets_the_reported_gender() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let data = private_data("findings_gender_line");
    std::fs::write(
        data.join("voices/zz_female"),
        "language en\ngender female\n",
    )
    .expect("voice file");
    let args = ["gender", "en+m3", "zz_female", "gmw/en", "nosuchvoice"].map(OsStr::new);
    assert_eq!(
        run_in(&data, &args),
        "gender=0\ngender=1\ngender=2\ngender=2\ngender=2\n"
    );
}

#[test]
fn a_voice_file_keeps_its_pitch_when_selected_by_name() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let data = private_data("findings_named_pitch");
    std::fs::write(
        data.join("voices/zz_high"),
        "name Zzhigh\nlanguage en 9\npitch 90 120\n",
    )
    .expect("voice file");
    for voice in ["Zzhigh", "zz_high"] {
        let args = ["cbwrite", voice, "1", "175", "0", "Hello there."].map(OsStr::new);
        assert_eq!(
            run_in(&data, &args),
            "buffers=12 samples=14954 hash=130e65dfa265a6dd\n",
            "{voice}"
        );
    }
}

#[test]
fn compiling_without_sources_fails_and_keeps_the_installed_dictionary() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let data = private_data("findings_compile_missing");
    let installed = std::fs::read(data.join("en_dict")).expect("installed dictionary");
    let prefix = format!("{}/src/", data.display());
    assert_eq!(compile(&data, "en-us", &prefix, "-"), "status=2\n");
    let after = std::fs::read(data.join("en_dict")).expect("dictionary");
    assert!(after == installed, "en_dict changed: {} bytes", after.len());
    assert!(!data.join("en-us_dict").exists());
}

#[test]
fn compiling_writes_the_dictionary_of_the_current_voice() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let data = private_data("findings_compile_voice");
    let installed = std::fs::read(data.join("en_dict")).expect("installed dictionary");
    std::fs::write(data.join("src/en_rules"), ".group h\n\th  h\n").expect("rules");
    let prefix = format!("{}/src/", data.display());
    assert_eq!(compile(&data, "en-us", &prefix, "-"), "status=0\n");
    let after = std::fs::read(data.join("en_dict")).expect("dictionary");
    assert!(after != installed, "en_dict was not rewritten");
    assert!(!data.join("en-us_dict").exists());
}

// APFS rejects file names that are not UTF-8.
#[cfg(not(target_os = "macos"))]
#[test]
fn data_and_source_paths_need_not_be_utf8() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let data = private_data(OsStr::from_bytes(b"findings_latin1_\xE9"));
    std::fs::write(
        data.join("voices/zz_female"),
        "language en\ngender female\n",
    )
    .expect("voice file");
    let args = ["gender", "zz_female"].map(OsStr::new);
    assert_eq!(run_in(&data, &args), "gender=0\ngender=2\n");
    let mut file = std::ffi::OsString::from("file:");
    file.push(data.join("voices/zz_female"));
    let args = [OsStr::new("gender"), &file];
    assert_eq!(run_in(&data, &args), "gender=0\ngender=2\n");
    let info = run_bytes_in(&data, &["info", "-"].map(OsStr::new));
    assert_eq!(info, [data.as_os_str().as_bytes(), b"\n"].concat());

    std::fs::write(data.join("src/en_rules"), ".group h\n\th  h\n").expect("rules");
    let mut prefix = data.join("src").into_os_string();
    prefix.push("/");
    let args = [
        OsStr::new("compile"),
        OsStr::new("en"),
        &prefix,
        OsStr::new("-"),
    ];
    assert_eq!(run_in(&data, &args), "status=0\n");
}

#[test]
fn compiling_reads_txt_sources_under_the_given_name() {
    if !have_data() {
        eprintln!("[SKIP] no espeak-ng-data");
        return;
    }
    let data = private_data("findings_compile_txt");
    std::fs::write(data.join("src/zz_rules.txt"), ".group h\n\th  h\n").expect("rules");
    std::fs::write(data.join("src/yy_rules"), ".group h\n\th  h\n").expect("rules");
    let prefix = format!("{}/src/", data.display());
    assert_eq!(compile(&data, "en", &prefix, "zz"), "status=0\n");
    assert_eq!(compile(&data, "en", &prefix, "yy"), "status=0\n");
    let read = |name: &str| std::fs::read(data.join(name)).expect("dictionary");
    assert!(
        read("zz_dict") == read("yy_dict"),
        "zz_rules.txt was not read"
    );
}

const FOUR_SENTENCES: &str = "One two three. Four five six. Seven eight nine. Ten eleven twelve.";

fn in_span(attribute: &str) -> String {
    format!("<speak><prosody {attribute}>{FOUR_SENTENCES}</prosody></speak>")
}

#[test]
fn callback_word_gap_write_keeps_the_open_volume_span() {
    assert_probe(
        &["cbwrite", "en", "7", "20", "1", &in_span("volume=\"soft\"")],
        "buffers=120 samples=155268 hash=f346ec5949db91db\n",
    );
}

#[test]
fn callback_rate_write_replaces_the_open_rate_span() {
    for (rate, want) in [
        ("175", "buffers=89 samples=114656 hash=46824128a0697368\n"),
        ("120", "buffers=126 samples=161790 hash=d147d90b7f521d85\n"),
    ] {
        assert_probe(
            &["cbwrite", "en", "1", rate, "1", &in_span("rate=\"slow\"")],
            want,
        );
    }
}

fn one_word(end: u32, samples: u32) -> String {
    format!(
        "ev 2 pos=1 len=0 sample=0 num=1\n\
         ev 1 pos=1 len=3 sample=0 num=1\n\
         ev 5 pos=3 len=0 sample={end} num=1\n\
         samples={samples}\n"
    )
}

#[test]
fn a_variant_keeps_its_voice_speed_until_the_rate_is_set_again() {
    let baked = one_word(8973, 9268);
    let rate = one_word(7124, 7944);
    let cases: [(&[&str], String); 5] = [
        (&["uk+f3", "say:так"], baked.clone()),
        (&["uk+f3", "param:1:175", "say:так"], rate.clone()),
        (&["param:1:175", "uk+f3", "say:так"], baked.clone()),
        (&["uk+f3", "cancel", "say:так"], rate),
        (
            &["uk+f3", "say:так", "say:так"],
            baked + &one_word(8979, 9268),
        ),
    ];
    for (steps, want) in cases {
        assert_probe(&[&["speeds"], steps].concat(), &want);
    }
}

fn word_of(len: u32, end: u32, samples: u32) -> String {
    format!(
        "ev 2 pos=1 len=0 sample=0 num=1\n\
         ev 1 pos=1 len={len} sample=0 num=1\n\
         ev 5 pos={len} len=0 sample={end} num=1\n\
         samples={samples}\n"
    )
}

fn spelled(len: u32, letters: [u32; 2], end: u32, samples: u32) -> String {
    let [second, third] = letters;
    format!(
        "ev 2 pos=1 len=0 sample=0 num=1\n\
         ev 1 pos=1 len={len} sample=0 num=1\n\
         ev 1 pos=1 len={len} sample={second} num=2\n\
         ev 1 pos=1 len={len} sample={third} num=3\n\
         ev 5 pos={len} len=0 sample={end} num=1\n\
         samples={samples}\n"
    )
}

#[test]
fn an_embedded_speed_carries_into_the_next_call() {
    let uk_fast = word_of(8, 4985, 5296);
    let en_fast = spelled(8, [2884, 4570], 9765, 9765);
    let cases: [(&[&str], String); 7] = [
        (
            &["uk+f3", "say:\u{1}250Sтак", "say:так"],
            uk_fast.clone() + &word_of(3, 4990, 5296),
        ),
        (
            &["en", "say:\u{1}250Sтак", "say:так"],
            en_fast.clone() + &spelled(3, [2884, 4573], 9764, 9764),
        ),
        (
            &["uk+f3", "say:\u{1}250Sтак", "en", "say:так"],
            uk_fast.clone() + &spelled(3, [2884, 4573], 9768, 9768),
        ),
        (
            &["en", "say:\u{1}250Sтак", "uk+f3", "say:так"],
            en_fast + &word_of(3, 6234, 6620),
        ),
        (
            &["uk+f3", "say:\u{1}250Sтак", "param:1:175", "say:так"],
            uk_fast.clone() + &word_of(3, 7124, 7944),
        ),
        (
            &["uk+f3", "say:\u{1}250Sтак", "cancel", "say:так"],
            uk_fast + &word_of(3, 7124, 7944),
        ),
        (
            &["en", "say:\u{1}+50Sтак", "say:\u{1}+50Sтак", "say:так"],
            spelled(8, [3265, 5323], 11371, 11371)
                + &spelled(8, [2515, 3844], 8151, 8151)
                + &spelled(3, [2515, 3831], 8131, 8131),
        ),
    ];
    for (steps, want) in cases {
        assert_probe(&[&["speeds"], steps].concat(), &want);
    }
}

#[test]
fn a_rate_the_callback_sets_after_the_markup_voice_carries_into_the_next_call() {
    let open = "peak:<speak><voice xml:lang=\"uk\" variant=\"2\">Один два три. Чотири.";
    let next = "peak:<speak>Один.</speak>";
    let cases = [
        ("late:40000:param:1:175", [(46668, 30212), (14213, 27391)]),
        ("late:40000:param:1:250", [(46668, 30212), (8449, 24191)]),
        ("late:1:param:1:250", [(40048, 30212), (8455, 27639)]),
        ("stop:1:param:1:250", [(1324, 30212), (8457, 28030)]),
        ("stop:1:cancel", [(1324, 30212), (14209, 26849)]),
        ("stop:1:", [(1324, 30212), (18853, 27420)]),
    ];
    for (step, calls) in cases {
        let want: String = calls
            .iter()
            .map(|(samples, peak)| format!("samples={samples} peak={peak}\n"))
            .collect();
        assert_probe(&["speeds", "en", step, open, next], &want);
    }
}

fn repeated_names(names: [u32; 3], end: u32) -> String {
    let [second, third, fourth] = names;
    format!(
        "ev 2 pos=1 len=0 sample=0 num=1\n\
         ev 1 pos=1 len=1 sample=0 num=1\n\
         ev 1 pos=6 len=1 sample={second} num=2\n\
         ev 1 pos=6 len=1 sample={third} num=3\n\
         ev 1 pos=6 len=1 sample={fourth} num=4\n\
         ev 5 pos=6 len=0 sample={end} num=1\n\
         samples={end}\n"
    )
}

#[test]
fn repeated_punctuation_names_read_the_speed_in_effect() {
    let fast_word = word_of(6, 1335, 1335);
    let cases: [(&[&str], String); 4] = [
        (
            &["say:\u{1}350Sa", "say:a ** b"],
            fast_word.clone() + &repeated_names([640, 6593, 12459], 14461),
        ),
        (
            &["say:\u{1}350Sa", "param:1:175", "say:a ** b"],
            fast_word + &repeated_names([1536, 12028, 22325], 28769),
        ),
        (
            &["param:1:350", "say:a ** b"],
            repeated_names([640, 6584, 12445], 14451),
        ),
        (
            &["say:\u{1}350Sa. b ** c"],
            "ev 2 pos=1 len=0 sample=0 num=1\n\
             ev 1 pos=1 len=6 sample=0 num=1\n\
             ev 5 pos=7 len=0 sample=1335 num=1\n\
             ev 5 pos=7 len=0 sample=4327 num=1\n\
             ev 2 pos=9 len=0 sample=4327 num=2\n\
             ev 1 pos=9 len=1 sample=4327 num=3\n\
             ev 1 pos=14 len=1 sample=5505 num=4\n\
             ev 1 pos=14 len=1 sample=11928 num=5\n\
             ev 1 pos=14 len=1 sample=17784 num=6\n\
             ev 5 pos=14 len=0 sample=19966 num=2\n\
             samples=19966\n"
                .to_string(),
        ),
    ];
    for (steps, want) in cases {
        assert_probe(&[&["speeds", "en", "param:5:1"], steps].concat(), &want);
    }
}

#[test]
fn a_rate_set_in_the_uri_callback_replaces_the_speed_of_an_earlier_call() {
    let fast = "peak:\u{1}250S One two.";
    let ukrainian = "peak:<speak><voice xml:lang=\"uk\" variant=\"2\">Один два.";
    let cases = [
        (
            "peak:One",
            "250",
            [(7411, 23875), (35959, 28516), (14550, 27616)],
        ),
        (fast, "120", [(8212, 27573), (87035, 27485), (36858, 28058)]),
        (fast, "175", [(8212, 27573), (55860, 26891), (23038, 28343)]),
        (
            ukrainian,
            "250",
            [(17212, 30212), (39061, 29861), (14540, 27323)],
        ),
        (
            ukrainian,
            "120",
            [(17212, 30212), (92131, 29461), (36837, 27166)],
        ),
    ];
    for (first, rate, want) in cases {
        let want = want.map(|(samples, peak)| format!("samples={samples} peak={peak}\n"));
        assert_probe(
            &[
                "speeds",
                "en",
                "param:7:0",
                first,
                &format!("uri:param:1:{rate}"),
                "peak:<speak><audio src=\"a.wav\">alt</audio> One two three. Four five six.</speak>",
                "peak:<speak>One two three.</speak>",
            ],
            &want.concat(),
        );
    }
}

#[test]
fn a_change_in_the_callback_that_stops_the_call_reaches_the_next_one() {
    let cases = [
        ("en", "", (9268, 27667), (16098, 20869)),
        ("en", "param:1:250", (9268, 27667), (11265, 19208)),
        ("uk", "param:1:250", (9268, 28885), (14133, 23021)),
        ("en+anikaRobot", "", (9268, 17594), (15006, 16679)),
        ("en+anikaRobot", "cancel", (9268, 17594), (15006, 20746)),
        ("en+anikaRobot", "en", (9268, 17594), (15888, 14013)),
        ("en+anikaRobot", "en+f2", (9268, 17594), (16417, 13995)),
        ("en+anikaRobot", "de", (9268, 17594), (21814, 14980)),
    ];
    for (voice, change, stopped, next) in cases {
        let line = |(samples, peak): (u32, u32)| format!("samples={samples} peak={peak}\n");
        assert_probe(
            &[
                "speeds",
                voice,
                &format!("stop:8000:{change}"),
                "peak:Hello there. Again and again.",
                "peak:This is a test.",
            ],
            &(line(stopped) + &line(next)),
        );
    }
}
