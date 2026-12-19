//! What `espeak_SetParameter` from the synth callback does to the call that is running.
//!
//! Expected values are from espeak-ng `f0fb11a8` through its C API with
//! `espeak_ng_SetRandSeed(1)`, retrieval mode and a fresh process per row. The text is one
//! sentence, then four of `This is VERY IMPORTANT news for everyone here. `. C applies a rate, word
//! gap or intonation write to the clauses it has not read yet. It applies pitch, range and
//! volume while it speaks, so those also change the rest of the clause the callback is in; the
//! port applies them from the next clause.
//!
//! A [`Run`] is the sample count, an FNV-1a style hash of the samples and a hash of every
//! event's type, text position, length, audio position and sample, in callback order.

use std::ffi::c_int;
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};

use espeak_ng::synthesize::cgen::SynthGlobals;

use crate::api::{
    espeak_SetParameter, espeak_SetSynthCallback, espeak_SetVoiceByName, espeak_Terminate,
};
use crate::intonation_tests::synth;
use crate::panic_tests::{data_parent, initialize, TURN};
use crate::types::{EspeakEvent, EE_OK, EVENT_LIST_TERMINATED, SSML};

const PARAM_RATE: i32 = 1;
const PARAM_VOLUME: i32 = 2;
const PARAM_PITCH: i32 = 3;
const PARAM_RANGE: i32 = 4;
const PARAM_WORDGAP: i32 = 7;
const PARAM_INTONATION: i32 = 9;

const FNV_BASIS: u64 = 14_695_981_039_346_656_037;
const FNV_PRIME: u64 = 1_099_511_628_211;

static PARAM: AtomicI32 = AtomicI32::new(0);
static VALUE: AtomicI32 = AtomicI32::new(0);
/// Callbacks with samples left up to and including the one that writes; 0 means no write is due.
static WRITE_AT: AtomicUsize = AtomicUsize::new(0);
static SAMPLES_SEEN: AtomicUsize = AtomicUsize::new(0);
static WRITE_STATUS: AtomicI32 = AtomicI32::new(EE_OK);
static WAV_HASH: AtomicU64 = AtomicU64::new(FNV_BASIS);
static EVENT_HASH: AtomicU64 = AtomicU64::new(FNV_BASIS);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    samples: usize,
    wav: u64,
    events: u64,
}

const fn run(samples: usize, wav: u64, events: u64) -> Run {
    Run {
        samples,
        wav,
        events,
    }
}

fn mix(hash: &AtomicU64, value: u64) {
    let next = (hash.load(Ordering::SeqCst) ^ value).wrapping_mul(FNV_PRIME);
    hash.store(next, Ordering::SeqCst);
}

fn hash_events(mut event: *const EspeakEvent) {
    // SAFETY: the library ends its event list with `EVENT_LIST_TERMINATED`, and the callback is
    // handed a null list or that list.
    while !event.is_null() && unsafe { (*event).type_ } != EVENT_LIST_TERMINATED {
        // SAFETY: as above, `event` is a live element of the list.
        let e = unsafe { &*event };
        for field in [
            e.type_,
            e.text_position,
            e.length,
            e.audio_position,
            e.sample,
        ] {
            mix(&EVENT_HASH, i64::from(field) as u64);
        }
        // SAFETY: the list ends at the terminator that was just ruled out.
        event = unsafe { event.add(1) };
    }
}

/// Hashes the buffer and its events, and writes `PARAM = VALUE` on the `WRITE_AT`th callback
/// that has samples.
///
/// # Safety
/// `wav` is null or points to `count` samples, and `events` is null or a terminated event list.
unsafe extern "C" fn write_once(wav: *mut i16, count: c_int, events: *mut EspeakEvent) -> c_int {
    hash_events(events);
    if wav.is_null() {
        return 0;
    }
    // SAFETY: the library passes its own buffer of `count` samples.
    let chunk = unsafe { std::slice::from_raw_parts(wav, usize::try_from(count).unwrap_or(0)) };
    for sample in chunk {
        mix(&WAV_HASH, u64::from(*sample as u16));
    }
    SAMPLES_SEEN.fetch_add(chunk.len(), Ordering::SeqCst);
    let due = WRITE_AT
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| match n {
            0 => None,
            1 => Some(0),
            n => Some(n - 1),
        })
        .is_ok_and(|before| before == 1);
    if due {
        let status = espeak_SetParameter(
            PARAM.load(Ordering::SeqCst),
            VALUE.load(Ordering::SeqCst),
            0,
        );
        WRITE_STATUS.store(status, Ordering::SeqCst);
    }
    0
}

const FIRST: &str = "This is the first sentence. ";
const NEWS: &str = "This is VERY IMPORTANT news for everyone here. ";

fn plain_text() -> String {
    format!("{FIRST}{}", NEWS.repeat(4))
}

fn ssml_text() -> String {
    format!("<speak>{}</speak>", plain_text())
}

/// A callback write of `param = value` at the `at`th buffer of the first call.
#[derive(Clone, Copy)]
struct Write {
    param: i32,
    value: i32,
    at: usize,
}

const fn write(param: i32, value: i32, at: usize) -> Write {
    Write { param, value, at }
}

fn one_call(text: &str, flags: u32) -> Run {
    SAMPLES_SEEN.store(0, Ordering::SeqCst);
    WAV_HASH.store(FNV_BASIS, Ordering::SeqCst);
    EVENT_HASH.store(FNV_BASIS, Ordering::SeqCst);
    synth(text, flags);
    run(
        SAMPLES_SEEN.load(Ordering::SeqCst),
        WAV_HASH.load(Ordering::SeqCst),
        EVENT_HASH.load(Ordering::SeqCst),
    )
}

/// Two calls of `text`, the callback writing in the first.
fn two_calls_of(text: &str, flags: u32, w: Write) -> [Run; 2] {
    let parent = data_parent().expect("espeak-ng-data");
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(initialize(&parent) > 0);
    // SAFETY: the name is a NUL-terminated literal.
    assert_eq!(unsafe { espeak_SetVoiceByName(c"en".as_ptr()) }, EE_OK);
    crate::settings::process_globals().restore(&SynthGlobals::default());
    PARAM.store(w.param, Ordering::SeqCst);
    VALUE.store(w.value, Ordering::SeqCst);
    WRITE_AT.store(w.at, Ordering::SeqCst);
    espeak_SetSynthCallback(Some(write_once));
    WRITE_STATUS.store(EE_OK, Ordering::SeqCst);
    let first = one_call(text, flags);
    assert_eq!(WRITE_STATUS.load(Ordering::SeqCst), EE_OK);
    WRITE_AT.store(0, Ordering::SeqCst);
    let second = one_call(text, flags);
    espeak_Terminate();
    [first, second]
}

fn two_calls(param: i32, value: i32, at: usize) -> [usize; 2] {
    let runs = two_calls_of(&plain_text(), 0, write(param, value, at));
    runs.map(|r| r.samples)
}

fn two_calls_ssml(param: i32, value: i32, at: usize) -> [usize; 2] {
    let runs = two_calls_of(&ssml_text(), SSML, write(param, value, at));
    runs.map(|r| r.samples)
}

macro_rules! needs_data {
    () => {
        if data_parent().is_none() {
            eprintln!("[SKIP] no espeak-ng-data");
            return;
        }
    };
}

#[test]
fn a_rate_written_in_the_first_clause_speeds_the_rest_of_the_call_like_c() {
    needs_data!();
    assert_eq!(two_calls(PARAM_RATE, 350, 1)[0], 163_767);
}

#[test]
fn a_rate_written_in_a_later_clause_leaves_the_clauses_before_it_like_c() {
    needs_data!();
    assert_eq!(two_calls(PARAM_RATE, 350, 40)[0], 193_790);
}

#[test]
fn a_rate_written_by_the_callback_stays_for_the_next_call_like_c() {
    needs_data!();
    assert_eq!(two_calls(PARAM_RATE, 350, 1), [163_767, 144_718]);
}

#[test]
fn intonation_written_in_the_first_clause_applies_to_the_rest_of_the_call_like_c() {
    needs_data!();
    assert_eq!(two_calls(PARAM_INTONATION, 256, 1), [290_184, 290_168]);
}

#[test]
fn a_rate_written_in_ssml_speeds_the_rest_of_the_call_like_c() {
    needs_data!();
    assert_eq!(two_calls_ssml(PARAM_RATE, 350, 1), [164_582, 145_533]);
    assert_eq!(two_calls_ssml(PARAM_RATE, 350, 40)[0], 194_605);
}

#[test]
fn intonation_written_in_ssml_applies_to_the_rest_of_the_call_like_c() {
    needs_data!();
    assert_eq!(two_calls_ssml(PARAM_INTONATION, 256, 1), [296_821, 296_805]);
}

type Expect = (usize, u64, u64);

struct Row {
    name: &'static str,
    write: Write,
    plain: [Expect; 2],
    ssml: [Expect; 2],
}

/// Parameters that C's translator reads for the clauses after the callback's clause.
const ROWS: [Row; 2] = [
    Row {
        name: "rate 350",
        write: write(PARAM_RATE, 350, 1),
        plain: [
            (163_767, 0x2a8d66a6f3f658da, 0x6c669c82fa100452),
            (144_718, 0x61796f1637b0328e, 0xa39fd41eac6f0b26),
        ],
        ssml: [
            (164_582, 0x6b12fa581351993e, 0x3e3f3b92039e07b1),
            (145_533, 0xa50b2c4afe5903ba, 0x4ae8806ac6501332),
        ],
    },
    Row {
        name: "word gap 30",
        write: write(PARAM_WORDGAP, 30, 1),
        plain: [
            (513_016, 0x4711184e5b552529, 0xc981e3625bd7f84b),
            (549_474, 0x5a8ed78ec878b39a, 0x3adafae32d24f0d0),
        ],
        ssml: [
            (519_653, 0x5b49cdd6ad3d9cbb, 0x4614d358abd61a4e),
            (556_111, 0x0a43d3e434e7df4e, 0x06208a6466e44ece),
        ],
    },
];

/// Pitch, range and volume written in the last buffer of the first call: C's wave generator
/// reads them only in the next call.
const LATE: [Row; 3] = [
    Row {
        name: "pitch 90",
        write: write(PARAM_PITCH, 90, 210),
        plain: [
            (278_043, 0xf3824cecb17cdb6d, 0x54df900b4c7da3b8),
            (276_294, 0x11c56fd86ae434c6, 0xdbe4fe35aae133b8),
        ],
        ssml: [
            (284_680, 0x29793a00527bbc87, 0xf35dcea04212056f),
            (282_931, 0x03f1fab1031111d2, 0xcfd36942cbb26171),
        ],
    },
    Row {
        name: "range 20",
        write: write(PARAM_RANGE, 20, 210),
        plain: [
            (278_043, 0xf3824cecb17cdb6d, 0x54df900b4c7da3b8),
            (278_385, 0x1d725f143df9dbd6, 0xefef28ecb9a8fbdc),
        ],
        ssml: [
            (284_680, 0x29793a00527bbc87, 0xf35dcea04212056f),
            (285_022, 0xebbc41590bbb7b02, 0xe1e9a43efe52bd75),
        ],
    },
    Row {
        name: "volume 200",
        write: write(PARAM_VOLUME, 200, 210),
        plain: [
            (278_043, 0xf3824cecb17cdb6d, 0x54df900b4c7da3b8),
            (278_071, 0xc133773930a38f1e, 0xe220faecb6df1422),
        ],
        ssml: [
            (284_680, 0x29793a00527bbc87, 0xf35dcea04212056f),
            (284_708, 0xf1337e8f0afa7eda, 0xe44a26c39bb99b40),
        ],
    },
];

/// SSML markup adds buffers before the write point, so the write index shifts.
const SSML_EXTRA_BUFFERS: usize = 4;

fn mismatches(rows: &[Row], ssml: bool) -> Vec<String> {
    let (text, flags) = if ssml {
        (ssml_text(), SSML)
    } else {
        (plain_text(), 0)
    };
    rows.iter()
        .filter_map(|row| {
            let late = row.write.at > 1;
            let at = row.write.at + usize::from(ssml && late) * SSML_EXTRA_BUFFERS;
            let w = Write { at, ..row.write };
            let want = if ssml { row.ssml } else { row.plain };
            let got = two_calls_of(&text, flags, w).map(|r| (r.samples, r.wav, r.events));
            (got != want).then(|| format!("{}: {got:x?} != {want:x?}", row.name))
        })
        .collect()
}

fn assert_like_c(rows: &[Row], ssml: bool) {
    let bad = mismatches(rows, ssml);
    assert!(
        bad.is_empty(),
        "(samples, wav hash, event hash) per call:\n{}",
        bad.join("\n")
    );
}

#[test]
fn rate_and_word_gap_written_in_the_callback_match_c_for_plain_text() {
    needs_data!();
    assert_like_c(&ROWS, false);
}

#[test]
fn rate_and_word_gap_written_in_the_callback_match_c_for_ssml() {
    needs_data!();
    assert_like_c(&ROWS, true);
}

#[test]
fn pitch_range_and_volume_written_late_in_the_callback_reach_the_next_plain_call_like_c() {
    needs_data!();
    assert_like_c(&LATE, false);
}

#[test]
fn pitch_range_and_volume_written_late_in_the_callback_reach_the_next_ssml_call_like_c() {
    needs_data!();
    assert_like_c(&LATE, true);
}

#[test]
fn a_word_gap_written_after_an_embedded_rate_keeps_the_rate_like_c() {
    needs_data!();
    let text = "<speak><prosody rate=\"fast\">Hello there my friend.</prosody> \
                Another sentence follows here. And the last one ends.</speak>";
    let got =
        two_calls_of(text, SSML, write(PARAM_WORDGAP, 30, 1)).map(|r| (r.samples, r.wav, r.events));
    assert_eq!(
        got,
        [
            (124_247, 0x2958_78a5_e7c0_1694, 0x9811_0a41_3c9c_4e84),
            (143_825, 0x97fb_4045_cba8_4cfe, 0xa768_3c97_37c8_d770),
        ]
    );
}

#[test]
fn a_rate_written_before_a_pause_only_clause_matches_c() {
    needs_data!();
    let text = "<speak>Hello there my friend. <break time=\"500ms\"/> Another sentence follows \
                here. And the last one ends.</speak>";
    let got =
        two_calls_of(text, SSML, write(PARAM_RATE, 350, 1)).map(|r| (r.samples, r.wav, r.events));
    assert_eq!(
        got,
        [
            (64_807, 0xe83f_b663_59ae_e0aa, 0x39a2_7812_ef5c_7975),
            (55_834, 0x0a39_e46b_9ac7_1614, 0x59c1_c7c5_72e4_0df1),
        ]
    );
}

#[test]
fn a_rate_written_before_an_event_only_clause_matches_c() {
    needs_data!();
    let text = "<speak>Hello there my friend. <mark name=\"m\"/> Another sentence follows \
                here. And the last one ends.</speak>";
    let got =
        two_calls_of(text, SSML, write(PARAM_RATE, 350, 1)).map(|r| (r.samples, r.wav, r.events));
    assert_eq!(
        got,
        [
            (61_738, 0x29f2_73d1_44d9_b7f0, 0x72d1_8402_6ec1_7b63),
            (45_690, 0xbe3f_9e7e_e9a3_9f54, 0xfbbd_e8dc_4386_58cd),
        ]
    );
}

#[test]
fn a_rate_written_after_a_voice_switch_keeps_the_voice_like_c() {
    needs_data!();
    let text = "<speak><voice xml:lang=\"pl\">tak jest dobrze.</voice> Hello there my friend. \
                Another sentence follows here. And the last one ends.</speak>";
    let got =
        two_calls_of(text, SSML, write(PARAM_RATE, 350, 1)).map(|r| (r.samples, r.wav, r.events));
    assert_eq!(
        got,
        [
            (67_926, 0xd205_2828_8be9_f533, 0x4a73_3f7f_446f_2b71),
            (58_042, 0x96e0_159f_a279_710d, 0x0d73_72d5_0bc3_d614),
        ]
    );
}
