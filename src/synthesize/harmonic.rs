//! The harmonic back end, for a voice without a data directory.

use super::{
    annotate_codes, apply_echo, flush_run, flutter_factor, intonation, phondata, setlengths,
    synthesize_phoneme_info, AnnCode, PcmSink, PhonemeInfo, PhonemeRender, VoiceParams,
    END_SILENCE_MS,
};
use crate::cast::sat;
use crate::phoneme::{PhonemeData, PH_VOWEL};
use crate::translate::{EmbeddedCmd, PhonemeCode};

const WORD_GAP_MS: f64 = 10.0;
/// Base lengths already match the lengthened final word, so non-final words are shortened.  This
/// approximates, not models, C's per-syllable final lengthening.
const NONFINAL_LEN: f64 = 0.85;
const MIN_PITCH_HZ: f64 = 25.0;

/// Consecutive formant phonemes, rendered as one run so that frames interpolate across phoneme
/// boundaries.  `amps`, `pitch` and `speed` parallel `frames`.
#[derive(Default)]
struct FormantRun {
    frames: Vec<phondata::SpectFrame>,
    amps: Vec<f64>,
    pitch: Vec<f64>,
    speed: Vec<f64>,
    /// The frame index of each vowel's centre, the syllable anchors for `SmoothSpect`.
    centres: Vec<usize>,
}

impl FormantRun {
    /// Anchor a vowel on its loudest (highest-RMS) frame.
    fn mark_centre(&mut self, frames: &[phondata::SpectFrame]) {
        if let Some((rel, _)) = frames.iter().enumerate().max_by_key(|(_, f)| f.rms) {
            self.centres.push(self.frames.len() + rel);
        }
    }

    fn append(
        &mut self,
        frames: Vec<phondata::SpectFrame>,
        amp: f64,
        pitch: impl IntoIterator<Item = f64>,
        speed: f64,
    ) {
        self.amps.extend(std::iter::repeat_n(amp, frames.len()));
        self.pitch.extend(pitch);
        self.speed.extend(std::iter::repeat_n(speed, frames.len()));
        self.frames.extend(frames);
    }
}

/// What the inline commands read so far set.  The factors are relative to the utterance's own
/// rate, pitch and amplitude; the running values use the `-s`, `-p` and `-a` units.
struct Embedded {
    speed: f64,
    pitch: f64,
    amp: f64,
    rate_wpm: i32,
    pitch_value: i32,
    volume: i32,
}

impl Embedded {
    fn new(voice: &VoiceParams) -> Self {
        Embedded {
            speed: 1.0,
            pitch: 1.0,
            amp: 1.0,
            rate_wpm: voice.user_rate_wpm as i32,
            pitch_value: voice.user_pitch as i32,
            volume: voice.user_volume as i32,
        }
    }

    fn apply(&mut self, cmd: &EmbeddedCmd, voice: &VoiceParams) {
        match cmd.letter {
            'S' => self.set_rate(running_value(cmd, self.rate_wpm), voice),
            'P' => self.set_pitch(running_value(cmd, self.pitch_value), voice),
            'A' => self.set_volume(running_value(cmd, self.volume), voice),
            _ => {}
        }
    }

    /// Uses the `speed_lookup` curve of the voice's own rate, or a scoped `<prosody rate>` would
    /// stretch further than the whole-utterance form.
    fn set_rate(&mut self, wpm: i32, voice: &VoiceParams) {
        self.rate_wpm = wpm.clamp(80, 450);
        let now = setlengths::speed_duration_factor(self.rate_wpm as u32);
        self.speed = ratio(now, setlengths::speed_duration_factor(voice.user_rate_wpm));
    }

    fn set_pitch(&mut self, value: i32, voice: &VoiceParams) {
        self.pitch_value = value.clamp(0, 100);
        let now = intonation::base_pitch_hz(82.0, self.pitch_value as u32);
        self.pitch = ratio(now, intonation::base_pitch_hz(82.0, voice.user_pitch));
    }

    fn set_volume(&mut self, value: i32, voice: &VoiceParams) {
        self.volume = value.clamp(0, 200);
        self.amp = ratio(self.volume as f64, voice.user_volume as f64);
    }
}

fn running_value(cmd: &EmbeddedCmd, current: i32) -> i32 {
    let value = cmd.value.max(0);
    match cmd.relative {
        1 => current.saturating_add(value),
        -1 => current.saturating_sub(value),
        _ => value,
    }
}

/// `now / base`, or 1.0 for a `base` that is not positive.
fn ratio(now: f64, base: f64) -> f64 {
    if base > 0.0 {
        now / base
    } else {
        1.0
    }
}

/// One syllable per vowel with its stress; the clause's tune gives each a pitch span and contour
/// (C's `CalcPitches`).
fn clause_syllables(
    codes: &[PhonemeCode],
    annotated: &[AnnCode],
    intonation_group: usize,
) -> Vec<intonation::Syllable> {
    let clause_type = match codes.iter().rev().find_map(|c| c.clause_char) {
        Some(',' | ';' | ':') => 1,
        Some('?') => 2,
        Some('!') => 3,
        _ => 0,
    };
    let mut syllables: Vec<_> = annotated
        .iter()
        .filter_map(|a| match a {
            AnnCode::Phoneme(info) if info.ph_type == PH_VOWEL => {
                Some(intonation::Syllable::new(info.stress_level))
            }
            _ => None,
        })
        .collect();
    let tone = intonation::tone_for_clause(intonation_group, clause_type);
    intonation::calc_pitches(&mut syllables, tone, None);
    syllables
}

struct Renderer<'a> {
    voice: &'a VoiceParams,
    phdata: &'a PhonemeData,
    word_marks: &'a mut Vec<usize>,
    sentence_marks: &'a mut Vec<usize>,
    speed_factor: f64,
    total_words: usize,
    word_idx: usize,
    phoneme_idx: usize,
    syllables: std::vec::IntoIter<intonation::Syllable>,
    /// The pitch that consonants take from the syllable around them.
    carried_pitch: f64,
    embedded: Embedded,
    run: FormantRun,
    output: Vec<i16>,
    wavephase: i32,
    /// Samples already handed to the sink; marks are absolute, so they are offset by these.
    flushed: usize,
}

/// Render `codes`, which must not be empty.  Each clause boundary hands the audio so far to `sink`
/// and the rest is returned, as `Synthesizer::render` describes.  A voice with echo hands nothing to
/// `sink`: all its audio is returned.
pub(super) fn render(
    voice: &VoiceParams,
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    word_marks: &mut Vec<usize>,
    sentence_marks: &mut Vec<usize>,
    sink: &mut PcmSink<'_>,
) -> Vec<i16> {
    let annotated = annotate_codes(codes, phdata);
    let boundaries = annotated
        .iter()
        .filter(|a| matches!(a, AnnCode::WordBoundary))
        .count();
    let renderer = Renderer {
        voice,
        phdata,
        word_marks,
        sentence_marks,
        speed_factor: 100.0 / voice.speed_percent.max(1) as f64,
        total_words: boundaries + 1,
        word_idx: 0,
        phoneme_idx: 0,
        syllables: clause_syllables(codes, &annotated, voice.intonation_group).into_iter(),
        carried_pitch: voice.pitch_hz as f64,
        embedded: Embedded::new(voice),
        run: FormantRun::default(),
        output: Vec::new(),
        wavephase: i32::MAX,
        flushed: 0,
    };
    renderer.render(&annotated, sink)
}

impl Renderer<'_> {
    fn render(mut self, annotated: &[AnnCode], sink: &mut PcmSink<'_>) -> Vec<i16> {
        self.word_marks.push(0);
        let stopped = annotated.iter().any(|ann| self.code(ann, sink));
        self.flush();
        let spoke = !self.output.is_empty() || self.flushed > 0;
        if spoke && !self.voice.no_final_pause && !stopped {
            self.gap(self.silence_samples(END_SILENCE_MS));
        }
        // Last, so that the echo tail rings into the trailing silence.
        apply_echo(
            &mut self.output,
            self.voice.echo_delay_samples,
            self.voice.echo_amp,
        );
        self.output
    }

    /// Render one code.  Returns true when the sink asks to stop.
    fn code(&mut self, ann: &AnnCode, sink: &mut PcmSink<'_>) -> bool {
        match ann {
            AnnCode::Embedded(cmd) => self.embedded.apply(cmd, self.voice),
            AnnCode::Pause(ms) => self.gap(self.silence_samples(*ms)),
            AnnCode::ClauseBoundary(ms) => return self.end_clause(*ms, sink),
            AnnCode::WordBoundary => self.end_word(),
            AnnCode::PrepauseSamples(n) => self.gap(*n),
            AnnCode::Phoneme(info) => self.phoneme(info),
        }
        false
    }

    fn silence_samples(&self, ms: f64) -> usize {
        sat((ms / 1000.0) * 22050.0 * self.speed_factor * self.embedded.speed)
    }

    fn flush(&mut self) {
        flush_run(
            &mut self.run.frames,
            &mut self.run.amps,
            &mut self.run.pitch,
            &mut self.run.speed,
            &mut self.run.centres,
            &mut self.output,
            self.voice,
            &mut self.wavephase,
        );
    }

    fn gap(&mut self, samples: usize) {
        self.flush();
        self.output.extend(std::iter::repeat_n(0i16, samples));
    }

    /// The gap is short because the perceived gap between words comes mostly from stop prepauses.
    fn end_word(&mut self) {
        self.gap(self.silence_samples(WORD_GAP_MS));
        self.word_idx += 1;
        self.word_marks.push(self.flushed + self.output.len());
    }

    /// Returns true when the sink asks to stop.  Echo rings across clause boundaries, so a voice
    /// with echo keeps all its audio for the final chunk.
    fn end_clause(&mut self, ms: f64, sink: &mut PcmSink<'_>) -> bool {
        self.gap(self.silence_samples(ms));
        let start = self.flushed + self.output.len();
        self.sentence_marks.push(start);
        self.word_marks.push(start);
        if let Some(sink) = sink.as_mut().filter(|_| self.voice.echo_amp == 0) {
            if sink(&self.output, false) {
                return true;
            }
            self.flushed += self.output.len();
            self.output.clear();
        }
        false
    }

    fn phoneme(&mut self, info: &PhonemeInfo) {
        self.phoneme_idx += 1;
        let is_vowel = info.ph_type == PH_VOWEL;
        let syllable = is_vowel.then(|| self.syllables.next()).flatten();
        if let Some(syl) = syllable {
            self.carried_pitch = self.syllable_hz(&syl, 0.5);
        }
        match synthesize_phoneme_info(
            info,
            self.phdata,
            self.phoneme_speed(),
            self.voice.formant_factor,
            self.voice.stress_lengths.as_ref(),
        ) {
            PhonemeRender::Frames {
                frames,
                amp_factor,
                lead_silence,
                trail_silence,
            } => {
                self.gap_if_any(lead_silence);
                if is_vowel {
                    self.run.mark_centre(&frames);
                }
                let amp =
                    amp_factor * self.voice.stress_amp_ratio(info.stress_level) * self.embedded.amp;
                let pitch = self.frame_pitches(syllable, frames.len());
                self.run.append(frames, amp, pitch, self.embedded.speed);
                self.gap_if_any(trail_silence);
            }
            PhonemeRender::Pcm(pcm) => {
                self.flush();
                self.output.extend_from_slice(&pcm);
            }
        }
    }

    /// `PauseBefore` and `PauseAfter` end the formant run only when they ask for silence.
    fn gap_if_any(&mut self, samples: usize) {
        if samples > 0 {
            self.gap(samples);
        }
    }

    fn phoneme_speed(&self) -> f64 {
        let word_speed = if self.word_idx + 1 < self.total_words {
            self.speed_factor * NONFINAL_LEN
        } else {
            self.speed_factor
        };
        word_speed * self.embedded.speed
    }

    fn syllable_hz(&self, syllable: &intonation::Syllable, position: f64) -> f64 {
        intonation::pitch_to_hz(
            syllable.pitch_at(position),
            self.voice.pitch_hz as f64,
            self.voice.pitch_range_units,
        )
    }

    /// The pitch of each of a phoneme's `count` frames.  A vowel glides through its syllable's
    /// envelope and leaves the end pitch to the consonants after it, as C does by holding
    /// `wdata.pitch` between vowels.
    fn frame_pitches(&mut self, syllable: Option<intonation::Syllable>, count: usize) -> Vec<f64> {
        let flutter = flutter_factor(self.phoneme_idx, self.voice.flutter);
        let Some(syl) = syllable.filter(|_| count > 1) else {
            let pitch = self.carried_pitch.max(MIN_PITCH_HZ) * flutter * self.embedded.pitch;
            return vec![pitch; count];
        };
        let last = (count - 1) as f64;
        let scale = flutter * self.embedded.pitch;
        self.carried_pitch = self.syllable_hz(&syl, 1.0);
        (0..count)
            .map(|i| self.syllable_hz(&syl, i as f64 / last).max(MIN_PITCH_HZ) * scale)
            .collect()
    }
}
