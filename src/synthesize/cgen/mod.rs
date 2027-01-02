//! A port of C espeak-ng's synthesis back end: `CalcPitches`, `CalcLengths`,
//! `Generate` and `wavegen.c`, driven clause by clause from the translator's
//! phoneme codes.

pub mod breath;
pub mod generate;
pub mod klatt;
pub mod langtab;
pub mod lengths;
pub mod phlist;
pub mod pitches;
pub mod speed;
pub mod splayer;
pub mod tone;
pub mod voice;
pub mod voicefile;
pub mod wavegen;

use crate::cast::sat;
use std::path::Path;

use crate::phoneme::PhonemeData;
use crate::soundicon::IconBudget;
use crate::synthesize::intonation::{parse_tunes, Tune};
use crate::synthesize::VoiceParams;
use crate::translate::{LastWord, PhonemeCode};
use phlist::{ClauseCodes, Ph, SFLAG_EMBEDDED};
use speed::Speed;
use voice::{LangSynth, WVoice};
use wavegen::{
    Wavegen, EMBEDDED_DEFAULT, EMBED_A, EMBED_P, EMBED_R, EMBED_S, EMBED_S2, N_EMBEDDED_VALUES,
};

/// What a queued marker announces (`espeakEVENT_*` of `DoMarker`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerKind {
    Word,
    Sentence,
    /// `EMBED_M`: the value is the name's offset in the clause reader's name data.
    Mark,
    /// `EMBED_U`: the value is the audio URI's offset in the clause reader's name data.
    Play,
    /// End of a clause; the value is `count_sentences`.
    End,
    /// `WavegenSetVoice`; the value is the new voice's sample rate.
    SampleRate,
    /// `DoPhonemeMarker`: the phoneme's name in `Marker::name`.
    Phoneme,
}

/// `DoMarker`'s payload: a source position, a word length and a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marker {
    pub kind: MarkerKind,
    pub pos: u32,
    pub len: u8,
    pub value: i32,
    /// The first 8 bytes of a phoneme name (`DoPhonemeMarker`'s `memcpy`); zero-padded.
    pub name: [u8; 8],
}

impl Marker {
    pub const fn new(kind: MarkerKind) -> Self {
        Marker {
            kind,
            pos: 0,
            len: 0,
            value: 0,
            name: [0; 8],
        }
    }

    /// The phoneme name `MarkerEvent` hands out as `id.string`.
    pub fn phoneme_name(&self) -> String {
        let end = self
            .name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.name.len());
        String::from_utf8_lossy(self.name.get(..end).unwrap_or_default()).into_owned()
    }
}

/// A marker the wave generator reached, with the message-wide sample offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub marker: Marker,
    pub sample: usize,
}

/// A pitch or amplitude envelope: one of the built-in `envelope_data[]`, or a
/// 128-byte table in `phondata`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Env {
    Builtin(usize),
    Data(usize),
}

/// One entry of C's `wcmdq`.  Frames are indices into the generator's arena.
#[derive(Clone, Debug)]
pub enum Wcmd {
    Pitch {
        len: i32,
        env: Env,
        p1: i32,
        p2: i32,
    },
    Amplitude {
        len: i32,
        env: Option<Env>,
        amp: i32,
    },
    Pause(i32),
    Wave {
        len: i32,
        addr: usize,
        scale: i32,
        amp: i32,
    },
    Wave2 {
        len: i32,
        max: i32,
        addr: usize,
        scale: i32,
        amp: i32,
    },
    Spect {
        spect2: bool,
        len: i32,
        modn: i32,
        fr1: usize,
        fr2: usize,
    },
    FmtAmplitude(i32),
    Embedded {
        cmd: i32,
        value: i32,
    },
    Marker(Marker),
}

/// `EMBED_M`: a named marker.
pub const EMBED_M: usize = 10;

/// `EMBED_*` number for an embedded command letter.
pub fn embed_code(letter: char) -> Option<usize> {
    Some(match letter {
        'P' => 1,
        'S' => 2,
        'A' => 3,
        'R' => 4,
        'H' => 5,
        'T' => 6,
        'I' => 7,
        'Y' => 9,
        'M' => EMBED_M,
        'B' => 12,
        'F' => 13,
        _ => return None,
    })
}

/// `SetEmbedded`'s value update: absolute, or relative by `sign` bits.
pub fn apply_embedded(cur: i32, sign: i32, value: i32, max: i32) -> i32 {
    let v = match sign {
        0x40 => cur.saturating_add(value),
        0x60 => cur.saturating_sub(value),
        _ => value,
    };
    v.clamp(0, max)
}

/// `embedded_value[EMBED_S]` after `DoEmbedded2` runs the speed command `cmd` on `wpm`.
pub fn embedded_speed_after(wpm: i32, cmd: &crate::translate::EmbeddedCmd) -> i32 {
    let sign = match cmd.relative {
        1 => 0x40,
        -1 => 0x60,
        _ => 0,
    };
    apply_embedded(wpm, sign, cmd.value, 2000)
}

fn read_tunes_line(data_dir: &Path, lang: &str) -> Option<Vec<String>> {
    let entry = crate::voices::list_voices(data_dir)
        .into_iter()
        .find(|v| v.language.eq_ignore_ascii_case(lang))?;
    let text = std::fs::read_to_string(data_dir.join("voices").join(&entry.file))
        .or_else(|_| std::fs::read_to_string(data_dir.join("lang").join(&entry.file)))
        .ok()?;
    text.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        (it.next() == Some("tunes")).then(|| it.map(str::to_string).collect())
    })
}

/// The translator options for `lang`, with the voice file's overrides.
pub fn lang_synth(data_dir: &Path, voice: &VoiceParams, tunes: &[Tune]) -> LangSynth {
    let lang = voice.lang.as_str();
    let mut t = LangSynth::for_lang(lang);
    t.stress_flags =
        crate::dictionary::stress::StressOpts::for_lang_in(lang, data_dir).stress_flags;
    if let Some(l) = voice.stress_lengths {
        t.stress_lengths = l.map(|v| v as i32);
    }
    for (slot, &a) in t.stress_amps.iter_mut().zip(&voice.stress_amps) {
        if a > 0 {
            *slot = a;
        }
    }
    if let Some(g) = crate::voices::voice_intonation(data_dir, lang) {
        t.intonation_group = g as usize;
    }
    if let Some(names) = read_tunes_line(data_dir, lang) {
        t.intonation_group = 0;
        for (slot, n) in t.tunes.iter_mut().zip(&names) {
            if let Some(k) = tunes.iter().position(|tu| &tu.name == n) {
                *slot = k;
            }
        }
    }
    t
}

fn with_dictionary_flags(mut t: LangSynth, data_dir: &Path, lang: &str) -> LangSynth {
    t.stress_flags =
        crate::dictionary::stress::StressOpts::for_lang_in(lang, data_dir).stress_flags;
    t
}

/// The generator voice for these parameters (`LoadVoice` + variant).
pub fn wvoice(voice: &VoiceParams) -> WVoice {
    let mut v = WVoice::default();
    if let Some((p1, p2)) = voice.voice_pitch {
        v.set_pitch(p1, p2);
    }
    let pcts = voice
        .formant_freq_pct
        .iter()
        .zip(&voice.formant_height_pct)
        .zip(&voice.formant_width_pct);
    for (i, ((&f, &h), &w)) in pcts.enumerate() {
        if (f, h, w) != (100, 100, 100) {
            v.set_formant(i, f, h, w, 0);
        }
    }
    if voice.echo_amp > 0 {
        let delay_ms = voice.echo_delay_samples as u128 * 1000 / 22050;
        v.echo_delay = i32::try_from(delay_ms).unwrap_or(i32::MAX);
        v.echo_amp = voice.echo_amp;
    }
    if voice.flutter > 0 {
        v.flutter = voice.flutter * 32;
    }
    v.tone_adjust = voice.tone_adjust;
    v
}

/// The translator options and generator voice a voice's files give.
fn load_voice(data_dir: &Path, params: &VoiceParams, tunes: &[Tune]) -> voicefile::Loaded {
    match voicefile::load(&params.voice_files, tunes) {
        Some(l) => voicefile::Loaded {
            tr: with_dictionary_flags(l.tr, data_dir, &params.lang),
            ..l
        },
        None => voicefile::Loaded {
            tr: lang_synth(data_dir, params, tunes),
            voice: wvoice(params),
            speed_voice: None,
        },
    }
}

/// `CalcLengths`' speed at each phoneme: each embedded speed command runs `SetSpeed(1)`, and the
/// speed after the last one carries to the next clause.
fn speeds_along(list: &[Ph], speed: &mut Speed, wpm: &mut i32, voice: &WVoice) -> Vec<Speed> {
    let mut sp = *speed;
    let mut out = Vec::with_capacity(list.len());
    for p in list {
        if p.synthflags & SFLAG_EMBEDDED != 0 {
            for c in p.embedded.iter().filter(|c| c.letter == 'S') {
                *wpm = embedded_speed_after(*wpm, c);
                sp.set(1, *wpm, voice);
            }
        }
        out.push(sp);
    }
    *speed = sp;
    out
}

/// Renders clause after clause, keeping the C engine's state between them.
pub struct Renderer<'a> {
    phdata: &'a PhonemeData,
    data_dir: std::path::PathBuf,
    base_lang: String,
    active: Option<String>,
    pending_wvoice: Option<WVoice>,
    wave_flag: bool,
    sourceix: u32,
    /// The phoneme data with the sound icons' samples after it; empty without icons.
    icon_wave_data: Vec<u8>,
    icon_clips: Vec<generate::IconClip>,
    icon_budget: IconBudget,
    voice: WVoice,
    tr: LangSynth,
    tunes: Vec<Tune>,
    wavegen: Wavegen,
    speed: Speed,
    /// The voice that C's `LoadVoice` ran `SetSpeed(3)` with; `None` when its files have no
    /// `speed` keyword or the rate was set after the voice.
    load_speed_voice: Option<WVoice>,
    wpm_s: i32,
    wpm_s2: i32,
    no_final_pause: bool,
    phoneme_events: u32,
    max_clause_pause: i32,
    switched: std::collections::HashMap<String, PhonemeData>,
    emitted: usize,
    globals: SynthGlobals,
    embedded: [i32; N_EMBEDDED_VALUES],
    restart: Option<Restart>,
    stop_in: Option<usize>,
    pub events: Vec<RawEvent>,
}

/// What a restart after a callback's `SetParameter` keeps of the speed the carried clauses left,
/// once they have been replayed.
struct Restart {
    written: Written,
    speed: Option<(Speed, i32, i32)>,
}

/// The `amp` and pitches of one slot of C's static `phoneme_list`.
type Leftover = (i32, i32, i32);

/// The changes the next call applies when it starts: a selected voice, a set volume, a set rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingChanges {
    voice: bool,
    volume: bool,
    rate: bool,
}

/// What C keeps in file-scope statics between `espeak_Synth` calls: the slots of
/// `phoneme_list` and the wave generator. A clone shares the state; `default` starts empty.
#[derive(Clone, Default)]
pub struct SynthGlobals(std::sync::Arc<std::sync::Mutex<Carried>>);

#[derive(Clone)]
struct Carried {
    slots: Vec<Leftover>,
    wavegen: Option<Wavegen>,
    /// A voice was selected since the last call: `DoVoiceChange` queued it, and the wave
    /// generator installs it, and reports the sample rate, when the next call starts.
    voice_changed: bool,
    /// A voice was selected in the callback that stopped the last call: `WcmdqStop` dropped its
    /// queued `WCMD_VOICE`, so the next call gets only the roughness, the breath reset and the
    /// speeds that `LoadVoice` sets directly.
    voice_loaded: bool,
    /// `SetParameter(espeakVOLUME)` ran (`espeak_Cancel` runs it for every parameter), which
    /// recomputes the generator's amplitude and drops the echo's share of it.
    volume_set: bool,
    /// `option_tone_flags` as the `intonation` keyword of a voice selected inside the text of a
    /// call left it; `None` when no call did since the flags were last set.
    tone_flags: Option<i32>,
    /// A `<voice>` in a call's markup replaced the translator, so C's new translator has no
    /// intonation group and the one `SetParameter(INTONATION)` set for the previous voice is gone.
    group_dropped: bool,
    /// `Generate`'s `static int sourceix`, held per engine rather than per process.
    sourceix: u32,
    /// The embedded speed (`speed`, `wpm_s`, `wpm_s2`) the last render ended with; `None` until
    /// a render stores one.
    speed: Option<(Speed, i32, i32)>,
    /// `SetParameter(espeakRATE)` ran since the last call (`espeak_Cancel` runs it for every
    /// parameter), so the next call starts from the caller's rate, not the carried speed.
    rate_set: bool,
    /// `word_phonemes`: the last word any call translated.
    last_word: LastWord,
}

impl Default for Carried {
    fn default() -> Self {
        Carried {
            slots: Vec::new(),
            wavegen: None,
            voice_changed: true,
            voice_loaded: false,
            volume_set: false,
            tone_flags: None,
            group_dropped: false,
            sourceix: 0,
            speed: None,
            rate_set: false,
            last_word: LastWord::default(),
        }
    }
}

impl std::fmt::Debug for SynthGlobals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SynthGlobals")
    }
}

impl SynthGlobals {
    /// A copy that no longer shares state with `self`.
    pub fn snapshot(&self) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(
            self.lock().clone(),
        )))
    }

    /// Sets the shared state back to what `snapshot` copied, for a call that renders again.
    pub fn restore(&self, snapshot: &Self) {
        let copy = snapshot.lock().clone();
        *self.lock() = copy;
    }

    /// A voice was selected (`espeak_SetVoiceByName` and its relatives); the next call
    /// installs it. Also true before the first call.
    pub fn mark_voice_changed(&self) {
        self.lock().voice_changed = true;
    }

    /// `espeak_Initialize` after a `Terminate`: `WavegenInit` resets part of the wave generator
    /// and the first call selects the default voice again; `phoneme_list` keeps its slots.
    /// `SetParameter(espeakRATE, espeakRATE_NORMAL)` drops a speed the last call carried.
    pub fn reinitialize(&self) {
        let mut carried = self.lock();
        if let Some(wavegen) = carried.wavegen.as_mut() {
            wavegen.reinit();
        }
        carried.voice_changed = true;
        carried.rate_set = true;
    }

    /// `espeak_SetParameter(espeakVOLUME, ...)` or `espeak_Cancel` ran since the last call.
    pub fn mark_volume_set(&self) {
        self.lock().volume_set = true;
    }

    /// The rate was set (`espeak_SetParameter(espeakRATE, ...)` or `Parameter::Rate`), or
    /// `espeak_Cancel` ran, since the last call.
    pub fn mark_rate_set(&self) {
        self.lock().rate_set = true;
    }

    /// What was selected or set since the last render, without consuming it.
    pub fn pending_changes(&self) -> PendingChanges {
        let carried = self.lock();
        PendingChanges {
            voice: carried.voice_changed,
            volume: carried.volume_set,
            rate: carried.rate_set,
        }
    }

    /// Marks the `changes` made in the callback that stopped the call, on top of what is already
    /// marked. `WcmdqStop` clears C's queue, so a voice in them is loaded but never installed.
    pub fn mark_stopped_changes(&self, changes: PendingChanges) {
        let mut carried = self.lock();
        carried.voice_loaded |= changes.voice;
        carried.volume_set |= changes.volume;
        carried.rate_set |= changes.rate;
    }

    /// The `embedded_value[EMBED_S]` the next call starts with: what the last render left,
    /// `None` before any render or once the rate was set since.
    pub fn carried_embedded_speed(&self) -> Option<i32> {
        let carried = self.lock();
        carried
            .speed
            .filter(|_| !carried.rate_set)
            .map(|(_, wpm_s, _)| wpm_s)
    }

    /// A call's markup selected a voice whose `intonation` keyword set `option_tone_flags`,
    /// which stays set for the calls after it.
    pub fn set_tone_flags(&self, flags: i32) {
        self.lock().tone_flags = Some(flags);
    }

    /// The flags a call left, without consuming them.
    pub fn tone_flags(&self) -> Option<i32> {
        self.lock().tone_flags
    }

    /// The flags a call left, handed on to whoever keeps the engine's settings.
    pub fn take_tone_flags(&self) -> Option<i32> {
        self.lock().tone_flags.take()
    }

    /// A call's markup selected a `<voice>`: C's `DoVoiceChange` gives the next call a new
    /// translator, which carries no intonation group set for the previous voice.
    pub fn drop_intonation_group(&self) {
        self.lock().group_dropped = true;
    }

    /// Whether a markup voice change since the last `SetParameter(INTONATION)` dropped the group.
    pub fn intonation_group_dropped(&self) -> bool {
        self.lock().group_dropped
    }

    /// `SetParameter(INTONATION)` set a group again, so the drop no longer applies.
    pub fn restore_intonation_group(&self) {
        self.lock().group_dropped = false;
    }

    /// Whether the next call starts with a voice change, without consuming it.
    pub fn voice_changed(&self) -> bool {
        self.lock().voice_changed
    }

    /// The last word translated, which the next call's unknown `_^_` switch repeats.
    pub fn last_word(&self) -> LastWord {
        self.lock().last_word.clone()
    }

    /// Records the last word a call translated.
    pub fn set_last_word(&self, word: LastWord) {
        self.lock().last_word = word;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Carried> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// C's `SetParameter(espeakINTONATION)` on the voice it was set for: the group belongs to that
/// voice's translator, and `option_tone_flags` is the one global value both `SetParameter` and
/// the voice files write.
fn apply_intonation_param(tr: &mut LangSynth, p: crate::synthesize::IntonationParam) {
    if let Some(g) = p.group {
        tr.intonation_group = g;
    }
    if let Some(f) = p.tone_flags {
        tr.option_tone_flags = f;
    }
}

impl<'a> Renderer<'a> {
    pub fn new(phdata: &'a PhonemeData, data_dir: &Path, params: &VoiceParams) -> Self {
        let tunes = parse_tunes(&phdata.intonations);
        let voicefile::Loaded {
            mut tr,
            voice,
            speed_voice,
        } = load_voice(data_dir, params, &tunes);
        if let Some(v) = params.intonation_param {
            apply_intonation_param(&mut tr, v);
        }
        let mut ev: [i32; N_EMBEDDED_VALUES] = EMBEDDED_DEFAULT;
        let rate = params.user_rate_wpm as i32;
        ev[EMBED_S] = rate;
        ev[EMBED_S2] = rate;
        ev[EMBED_P] = params.user_pitch.min(99) as i32;
        ev[EMBED_A] = params.user_volume as i32;
        ev[EMBED_R] = params.user_range.min(99) as i32;
        let load_speed_voice = speed_voice.filter(|_| !params.rate_after_voice);
        let mut speed = Speed::default();
        speed.set(3, rate, load_speed_voice.as_ref().unwrap_or(&voice));
        let wavegen = Wavegen::new(voice.clone(), ev, params.rand_seed);
        Renderer {
            phdata,
            data_dir: data_dir.to_path_buf(),
            base_lang: params.lang.clone(),
            active: None,
            pending_wvoice: None,
            wave_flag: false,
            sourceix: 0,
            icon_wave_data: Vec::new(),
            icon_clips: Vec::new(),
            icon_budget: IconBudget::default(),
            voice,
            tr,
            tunes,
            wavegen,
            speed,
            load_speed_voice,
            wpm_s: rate,
            wpm_s2: rate,
            no_final_pause: params.no_final_pause,
            phoneme_events: params.phoneme_events,
            max_clause_pause: 0,
            switched: std::collections::HashMap::new(),
            emitted: 0,
            globals: SynthGlobals::default(),
            embedded: ev,
            restart: None,
            stop_in: None,
            events: Vec::new(),
        }
    }

    /// Continues from the state the previous call left in `globals`.
    pub fn with_globals(self, globals: &SynthGlobals) -> Self {
        self.with_restart(globals, Resumed::default())
    }

    /// [`Self::with_globals`] for a pass that first replays the clauses of `carried`. The replay
    /// starts from the configured speed, and the speed those clauses left comes back after it.
    /// Only the parameters in `carried.written` replace the embedded values the globals hold, as
    /// C's `SetParameter` leaves everything else alone.
    pub fn with_restart(mut self, globals: &SynthGlobals, carried: Resumed) -> Self {
        let replays = carried.clauses > 0;
        let written = carried.written.filter(|_| replays);
        self.globals = globals.clone();
        let (stored, speed, (voice_changed, voice_loaded, volume_set, rate_set)) = {
            let mut carried = self.globals.lock();
            let flags = (
                std::mem::take(&mut carried.voice_changed),
                std::mem::take(&mut carried.voice_loaded),
                std::mem::take(&mut carried.volume_set),
                std::mem::take(&mut carried.rate_set),
            );
            self.sourceix = carried.sourceix;
            (carried.wavegen.take(), carried.speed, flags)
        };
        if let Some(carried) = speed.filter(|_| !replays && !rate_set) {
            self.carry_speed(carried, voice_changed || voice_loaded);
        }
        if let Some(mut wavegen) = stored {
            if voice_loaded {
                wavegen.set_global_roughness(self.voice.roughness);
                wavegen.reset_breath();
            }
            match written {
                Some(w) => {
                    wavegen.resume_written(self.voice.clone(), self.embedded, w, voice_changed)
                }
                None => {
                    wavegen.resume(self.voice.clone(), self.embedded, voice_changed, volume_set)
                }
            }
            self.wavegen = wavegen;
        }
        let written = written.unwrap_or(Written {
            rate: rate_set,
            ..Written::default()
        });
        self.restart = replays.then_some(Restart { written, speed });
        self
    }

    /// C keeps `speed` and `embedded_value[EMBED_S]` between calls until `SetParameter(espeakRATE)`
    /// runs. A voice selected since the last call runs `SetSpeed(3)` on the carried value when
    /// its files have a `speed` keyword.
    fn carry_speed(&mut self, (speed, wpm_s, wpm_s2): (Speed, i32, i32), voice_changed: bool) {
        (self.speed, self.wpm_s, self.wpm_s2) = (speed, wpm_s, wpm_s2);
        (self.embedded[EMBED_S], self.embedded[EMBED_S2]) = (wpm_s, wpm_s2);
        if let Some(voice) = self.load_speed_voice.as_ref().filter(|_| voice_changed) {
            self.speed.set(3, wpm_s, voice);
        }
    }

    /// A written rate takes precedence over the restored speed.
    fn end_replay(&mut self) {
        let Some(Restart { written, speed }) = self.restart.take() else {
            return;
        };
        if let Some((speed, wpm_s, wpm_s2)) = speed {
            (self.speed, self.wpm_s, self.wpm_s2) = (speed, wpm_s, wpm_s2);
        }
        if written.rate {
            let rate = self.embedded[EMBED_S];
            (self.wpm_s, self.wpm_s2) = (rate, rate);
            self.speed.set(3, rate, &self.voice);
        }
    }

    /// The caller's callback stops after `samples` of the next clause: the generator freezes
    /// there and nothing after the clause runs, as `SpeakNextClause(2)` leaves C.
    pub fn stop_in_next_clause(&mut self, samples: usize) {
        self.stop_in = Some(samples);
    }

    /// Hands the generator back for the next call.
    fn store_globals(self) -> Vec<RawEvent> {
        let mut carried = self.globals.lock();
        carried.wavegen = Some(self.wavegen);
        carried.sourceix = self.sourceix;
        carried.speed = Some((self.speed, self.wpm_s, self.wpm_s2));
        drop(carried);
        self.events
    }

    /// `MakePhonemeList` never writes `amp` or the pitches of the two closing pauses, so they
    /// keep what the previous clause left in those slots of the static `phoneme_list`.
    fn inherit_closing_pauses(leftovers: &[Leftover], list: &mut [Ph]) {
        let n = list.len();
        for (i, p) in list.iter_mut().enumerate().skip(n.saturating_sub(2)) {
            (p.amp, p.pitch1, p.pitch2) = leftovers.get(i).copied().unwrap_or_default();
        }
    }

    fn remember_slots(leftovers: &mut Vec<Leftover>, list: &[Ph]) {
        if leftovers.len() < list.len() {
            leftovers.resize(list.len(), Leftover::default());
        }
        for (slot, p) in leftovers.iter_mut().zip(list) {
            *slot = (p.amp, p.pitch1, p.pitch2);
        }
    }

    /// Sample offsets of the word markers, in queue order.
    pub fn word_marks(&self) -> Vec<usize> {
        self.marks(MarkerKind::Word)
    }

    /// Sample offsets of the sentence markers, in queue order.
    pub fn sentence_marks(&self) -> Vec<usize> {
        self.marks(MarkerKind::Sentence)
    }

    fn marks(&self, kind: MarkerKind) -> Vec<usize> {
        self.events
            .iter()
            .filter(|e| e.marker.kind == kind)
            .map(|e| e.sample)
            .collect()
    }

    /// `TranslateClause`'s pause: an `empty` clause only makes up the
    /// previous pause, and the `last` clause, when `wordless` or with no end
    /// pause wanted, keeps just 10 ms.
    fn clause_pause(&mut self, pause: i32, empty: bool, wordless: bool, last: bool) -> i32 {
        let pause = if empty {
            let made_up = (pause - self.max_clause_pause).max(0);
            self.max_clause_pause += made_up;
            made_up
        } else {
            self.max_clause_pause = pause;
            pause
        };
        if last && (wordless || self.no_final_pause) {
            10
        } else {
            pause
        }
    }

    /// The sound-icon table (`soundicon_tab`): 16-bit clips `EMBED_I` plays by index.
    pub fn set_icons(&mut self, clips: &[Vec<i16>]) {
        self.icon_wave_data = if clips.is_empty() {
            Vec::new()
        } else {
            let samples = clips.iter().flatten().flat_map(|s| s.to_le_bytes());
            self.phdata
                .phondata
                .iter()
                .copied()
                .chain(samples)
                .collect()
        };
        let mut offset = 0;
        self.icon_clips = clips
            .iter()
            .map(|c| {
                let clip = generate::IconClip {
                    offset,
                    len: sat(c.len()),
                };
                offset += c.len() * 2;
                clip
            })
            .collect();
    }

    /// `SpeakNextClause` for a clause that ends in a voice change (`LoadVoiceVariant`,
    /// `DoVoiceChange`): the next voice is loaded before the clause reaches the generator and
    /// queued behind it, so the wavegen switches before the echo tail plays out. The next clause
    /// uses the new tables and formants; the embedded rate, pitch and volume stay.
    pub fn clause_then_voice(
        &mut self,
        clause: &ClauseCodes,
        start_sentence: bool,
        next: &VoiceParams,
    ) -> Vec<i16> {
        let loaded = load_voice(&self.data_dir, next, &self.tunes);
        self.wavegen.set_global_roughness(loaded.voice.roughness);
        self.wavegen.reset_breath();
        self.pending_wvoice = Some(loaded.voice.clone());
        let pcm = self.clause(clause, start_sentence);
        self.install_voice(next, loaded);
        pcm
    }

    /// A voice whose files run `SetSpeed(3)` sets the speed even after a caller's rate; a voice
    /// whose files run none keeps the speed the previous one set.
    fn install_voice(&mut self, params: &VoiceParams, loaded: voicefile::Loaded) {
        let voicefile::Loaded {
            mut tr,
            voice,
            speed_voice,
        } = loaded;
        self.select_table(&params.lang);
        if !tr.sets_tone_flags {
            tr.option_tone_flags = self.tr.option_tone_flags;
        }
        self.tr = tr;
        self.voice = voice;
        if let Some(v) = speed_voice {
            self.speed.set(3, self.wpm_s, &v);
        }
    }

    /// `SelectPhonemeTable(voice->phoneme_tab_ix)`: the table of `lang` serves the clauses
    /// that follow; the base language keeps the table the renderer was given.
    fn select_table(&mut self, lang: &str) {
        if lang == self.base_lang {
            self.active = None;
            return;
        }
        if !self.switched.contains_key(lang) {
            let Ok(mut pd) = PhonemeData::load(&self.data_dir) else {
                return;
            };
            if crate::translate::select_phoneme_table(&mut pd, &self.data_dir, lang).is_err() {
                return;
            }
            self.switched.insert(lang.to_string(), pd);
        }
        self.active = Some(lang.to_string());
    }

    /// `TranslateClause` to `CalcLengths`: the clause's phoneme list.  The speed its
    /// embedded commands set stays for the clauses after it.
    fn lengthed_list(
        &mut self,
        clause: &ClauseCodes,
        start_sentence: bool,
        post_pause: i32,
    ) -> phlist::Clause {
        let clause_type = clause.terminator.intonation() as usize;
        let tables = phlist::Tables {
            voice: active_table(self.phdata, &self.switched, self.active.as_deref()),
            base: self.phdata,
            base_lang: &self.base_lang,
            switched: &self.switched,
        };
        let mut c = phlist::build_list(
            &clause.codes,
            &tables,
            post_pause,
            start_sentence,
            self.tr.stress_flags,
        );
        if let Some(k) = clause.counters {
            let end = c.list.len().saturating_sub(2);
            if let Some(ph) = c.list.get_mut(end) {
                ph.source = Some(crate::translate::SourceIx {
                    ix: u32::from(k.end_ix),
                    len: 0,
                });
            }
        }
        Self::inherit_closing_pauses(&self.globals.lock().slots, &mut c.list);
        pitches::calc_pitches(
            &mut c.list,
            &self.tr,
            &self.tunes,
            clause_type,
            tables.voice,
        );
        let speeds = speeds_along(&c.list, &mut self.speed, &mut self.wpm_s, &self.voice);
        lengths::calc_lengths(&mut c.list, &self.tr, &|i| {
            speeds.get(i).or(speeds.last()).copied().unwrap_or_default()
        });
        c
    }

    /// `SpeakNextClause` while `skipping_text`: the clause is translated and its lengths
    /// set, but nothing reaches the generator.
    pub fn unspoken_clause(&mut self, clause: &ClauseCodes, start_sentence: bool) {
        let post_pause = self.clause_pause(
            clause.terminator.pause_ms() as i32,
            false,
            false,
            clause.eof,
        );
        let list = self.lengthed_list(clause, start_sentence, post_pause).list;
        Self::remember_slots(&mut self.globals.lock().slots, &list);
    }

    /// A clause the caller already has the audio of: the translator's state (voice, table and
    /// embedded speed) moves on as if it ran, while the generator, the slots, `wave_flag`,
    /// `sourceix` and `emitted` stay as the caller restored them and `events` is truncated to
    /// the restored length.
    fn replay_clause(
        &mut self,
        clause: &ClauseCodes,
        start_sentence: bool,
        unspoken: bool,
        next: Option<&VoiceParams>,
    ) {
        let wavegen = self.wavegen.clone();
        let slots = self.globals.lock().slots.clone();
        let (wave_flag, sourceix, emitted, events) = (
            self.wave_flag,
            self.sourceix,
            self.emitted,
            self.events.len(),
        );
        self.next_clause(clause, start_sentence, unspoken, next);
        self.wavegen = wavegen;
        self.globals.lock().slots = slots;
        (self.wave_flag, self.sourceix, self.emitted) = (wave_flag, sourceix, emitted);
        self.events.truncate(events);
    }

    fn next_clause(
        &mut self,
        clause: &ClauseCodes,
        start_sentence: bool,
        unspoken: bool,
        next: Option<&VoiceParams>,
    ) -> Vec<i16> {
        match next {
            _ if unspoken => {
                self.unspoken_clause(clause, start_sentence);
                Vec::new()
            }
            Some(voice) => self.clause_then_voice(clause, start_sentence, voice),
            None => self.clause(clause, start_sentence),
        }
    }

    pub fn clause(&mut self, clause: &ClauseCodes, start_sentence: bool) -> Vec<i16> {
        let empty = phlist::only_word_ends(&clause.codes);
        // Wordless: no speech, or only a word end that C leaves before the clause's own.
        let wordless = !phlist::has_speech(&clause.codes) || (empty && clause.codes.len() < 2);
        let post_pause = self.clause_pause(
            clause.terminator.pause_ms() as i32,
            empty,
            wordless,
            clause.eof,
        );
        let mut c = self.lengthed_list(clause, start_sentence, post_pause);
        let phdata = active_table(self.phdata, &self.switched, self.active.as_deref());
        let mut g =
            generate::Generator::new(phdata, &self.voice, &self.tr, self.speed, self.wpm_s2)
                .with_icons(&self.icon_clips)
                .with_icon_budget(&self.icon_budget)
                .with_wave_flag(self.wave_flag)
                .with_counters(clause.counters)
                .with_phoneme_events(self.phoneme_events)
                .with_sourceix(self.sourceix);
        g.generate(&mut c.list);
        self.sourceix = g.sourceix();
        Self::remember_slots(&mut self.globals.lock().slots, &c.list);
        self.speed = g.speed;
        self.wpm_s2 = g.embedded_s2_value();
        self.wave_flag = g.wave_flag();
        let base = self.emitted;
        let events = &mut self.events;
        let mut on_marker = |marker: &Marker, pos: usize| {
            events.push(RawEvent {
                marker: *marker,
                sample: base + pos,
            })
        };
        let wave_data: &[u8] = if self.icon_wave_data.is_empty() {
            &phdata.phondata
        } else {
            &self.icon_wave_data
        };
        if let Some(samples) = self.stop_in.take() {
            self.wavegen.stop_after(samples);
        }
        self.wavegen
            .run(&g.queue, &g.frames, wave_data, &mut on_marker);
        if self.wavegen.take_stopped() {
            let pcm = std::mem::take(&mut self.wavegen.out);
            self.emitted += pcm.len();
            return pcm;
        }
        if let Some(next) = self.pending_wvoice.take() {
            self.wavegen.change_voice(next);
            let marker = Marker {
                value: wavegen::SAMPLERATE,
                ..Marker::new(MarkerKind::SampleRate)
            };
            self.events.push(RawEvent {
                marker,
                sample: base + self.wavegen.out.len(),
            });
        }
        self.wavegen.finish();
        let pcm = std::mem::take(&mut self.wavegen.out);
        self.emitted += pcm.len();
        pcm
    }
}

fn active_table<'t>(
    base: &'t PhonemeData,
    tables: &'t std::collections::HashMap<String, PhonemeData>,
    active: Option<&str>,
) -> &'t PhonemeData {
    active.and_then(|lang| tables.get(lang)).unwrap_or(base)
}

/// The phoneme tables of the languages `phonSWITCH` markers name; a switched
/// word's phonemes are that table's, as C's `ph` pointers are.
fn switched_tables(
    codes: &[PhonemeCode],
    data_dir: &Path,
    own: &str,
) -> std::collections::HashMap<String, PhonemeData> {
    let mut out = std::collections::HashMap::new();
    load_switched_tables(codes, data_dir, own, &mut out);
    out
}

/// Adds to `out` the tables of the languages `codes` switch to that it lacks.
fn load_switched_tables(
    codes: &[PhonemeCode],
    data_dir: &Path,
    own: &str,
    out: &mut std::collections::HashMap<String, PhonemeData>,
) {
    for c in codes {
        let Some(crate::translate::CodeMarker::LangSwitch(lang)) = &c.marker else {
            continue;
        };
        if lang == own || out.contains_key(lang) {
            continue;
        }
        let Ok(mut pd) = PhonemeData::load(data_dir) else {
            continue;
        };
        if crate::translate::select_phoneme_table(&mut pd, data_dir, lang).is_ok() {
            out.insert(lang.clone(), pd);
        }
    }
}

/// What `render_clauses` needs besides the clauses: the voices a clause can switch to, the
/// sound icons, and the state carried between calls.
pub struct ClauseExtras<'a> {
    pub voices: &'a std::collections::HashMap<String, VoiceParams>,
    pub icons: &'a [Vec<i16>],
    /// How much of `icons` the call may still play.
    pub icon_budget: IconBudget,
    pub globals: &'a SynthGlobals,
    /// The caller's callback stopped inside clause `.0` after `.1` samples (all of the clause
    /// when `None`): later clauses are never read, as `SpeakNextClause(2)` leaves C.
    pub stop: Option<(usize, Option<usize>)>,
    /// How many leading clauses come before the start position; see
    /// [`Renderer::unspoken_clause`].
    pub unspoken: usize,
    /// Leading clauses that an earlier render with other settings already spoke.
    pub carried: Resumed,
}

/// The leading clauses of a call that an earlier render already spoke, for a call that goes on
/// with new settings from the generator state that render left in the globals.  The clauses are
/// replayed without audio, for the voice, the table and the embedded speed they leave.
/// `samples` is how much audio they made, so event positions go on from there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resumed {
    pub clauses: usize,
    pub samples: usize,
    /// The parameters a callback wrote since the clauses were spoken; `None` when the carried
    /// clauses were spoken with the settings that go on. Read only when `clauses > 0`.
    pub written: Option<Written>,
}

/// The parameters whose `SetParameter` rewrites C's `embedded_value`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub rate: bool,
    pub volume: bool,
    pub pitch: bool,
    pub range: bool,
}

/// Synthesize clauses as the SSML reader ended them (C `SpeakNextClause`): each keeps its
/// terminator and end-of-text flag, and the next clause starts a sentence only when this one
/// ended one.  `sink` receives each clause's audio and whether no further clause is due; it
/// returns `true` to end the rendering there.
pub fn render_clauses(
    clauses: &[ClauseCodes],
    phdata: &PhonemeData,
    data_dir: &Path,
    params: &VoiceParams,
    extras: ClauseExtras<'_>,
    sink: &mut dyn FnMut(&[i16], bool) -> bool,
) -> Vec<RawEvent> {
    let ClauseExtras {
        voices,
        icons,
        icon_budget,
        globals,
        stop,
        unspoken,
        carried,
    } = extras;
    let mut r = Renderer::new(phdata, data_dir, params).with_restart(globals, carried);
    r.emitted = carried.samples;
    r.set_icons(icons);
    r.icon_budget = icon_budget;
    let all: Vec<PhonemeCode> = clauses
        .iter()
        .flat_map(|c| c.codes.iter().cloned())
        .collect();
    r.switched = switched_tables(&all, data_dir, &params.lang);
    let mut session = ClauseSession {
        r,
        start_sentence: true,
        unspoken: 0,
        carried: carried.clauses,
    };
    for (ix, c) in clauses.iter().enumerate() {
        let stopping = stop.filter(|(at, _)| *at == ix);
        if let Some((_, Some(samples))) = stopping {
            session.r.stop_in_next_clause(samples);
        }
        let pcm = session.step(c, ix < unspoken, voices);
        let last = stopping.is_some() || ix + 1 == clauses.len();
        if sink(&pcm, last) || stopping.is_some() {
            break;
        }
    }
    session.finish()
}

/// [`render_clauses`] fed one batch at a time, as C's `SpeakNextClause` runs on across
/// `espeak_Synth` calls: the renderer and the sentence start carry from each batch into the
/// next, so the batches sound as one slice of all their clauses would.
pub struct ClauseSession<'a> {
    r: Renderer<'a>,
    start_sentence: bool,
    unspoken: usize,
    carried: usize,
}

impl<'a> ClauseSession<'a> {
    pub fn new(
        phdata: &'a PhonemeData,
        data_dir: &Path,
        params: &VoiceParams,
        globals: &SynthGlobals,
        icon_budget: IconBudget,
        carried: Resumed,
    ) -> Self {
        // `carried`: see [`Resumed`].
        let mut r = Renderer::new(phdata, data_dir, params).with_restart(globals, carried);
        r.icon_budget = icon_budget;
        r.emitted = carried.samples;
        ClauseSession {
            r,
            start_sentence: true,
            unspoken: 0,
            carried: carried.clauses,
        }
    }

    /// Does not generate the next `clauses` clauses of the session, across batches; each
    /// still yields an empty chunk.
    #[must_use]
    pub fn with_unspoken(mut self, clauses: usize) -> Self {
        self.unspoken = clauses;
        self
    }

    /// Replaces the sound-icon table with `icons`, which holds every icon loaded so far.
    pub fn set_icons(&mut self, icons: &[Vec<i16>]) {
        self.r.set_icons(icons);
    }

    /// Renders `clauses`, handing `sink` each clause's audio and whether it ends the batch;
    /// `true` from `sink` stops the session there and is returned.
    pub fn render(
        &mut self,
        clauses: &[ClauseCodes],
        voices: &std::collections::HashMap<String, VoiceParams>,
        sink: &mut dyn FnMut(&[i16], bool) -> bool,
    ) -> bool {
        clauses.iter().enumerate().any(|(ix, c)| {
            let skipped = self.unspoken > 0;
            self.unspoken = self.unspoken.saturating_sub(1);
            let pcm = self.step(c, skipped, voices);
            sink(&pcm, ix + 1 == clauses.len())
        })
    }

    /// The events of the clauses rendered since the last call.
    pub fn take_events(&mut self) -> Vec<RawEvent> {
        std::mem::take(&mut self.r.events)
    }

    /// Hands the generator back for the next call and returns the events not yet taken.
    pub fn finish(self) -> Vec<RawEvent> {
        self.r.store_globals()
    }

    fn step(
        &mut self,
        c: &ClauseCodes,
        unspoken: bool,
        voices: &std::collections::HashMap<String, VoiceParams>,
    ) -> Vec<i16> {
        self.load_switched(&c.codes);
        let opens_sentence = c.counters.map_or(self.start_sentence, |k| k.new_sentence);
        let next = c.voice_after.as_ref().and_then(|id| voices.get(id));
        let pcm = if self.carried > 0 {
            self.carried -= 1;
            self.r.replay_clause(c, opens_sentence, unspoken, next);
            if self.carried == 0 {
                self.r.end_replay();
            }
            Vec::new()
        } else {
            self.r.next_clause(c, opens_sentence, unspoken, next)
        };
        self.start_sentence = c.terminator.is_sentence();
        if let Some(word) = &c.last_word {
            self.r.globals.set_last_word(word.clone());
        }
        pcm
    }

    fn load_switched(&mut self, codes: &[PhonemeCode]) {
        let r = &mut self.r;
        load_switched_tables(codes, &r.data_dir, &r.base_lang, &mut r.switched);
    }
}

/// Synthesize a whole code stream; `sink` is that of [`render_clauses`].  The `carried` clauses
/// yield empty audio; see [`Resumed`].
pub fn render(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    params: &VoiceParams,
    globals: &SynthGlobals,
    carried: Resumed,
    sink: &mut dyn FnMut(&[i16], bool) -> bool,
) -> (Vec<usize>, Vec<usize>) {
    let clauses = phlist::split_clauses(codes);
    let mut r = Renderer::new(phdata, data_dir, params).with_restart(globals, carried);
    r.emitted = carried.samples;
    r.switched = switched_tables(codes, data_dir, &params.lang);
    let mut start_sentence = true;
    for (ix, c) in clauses.iter().enumerate() {
        let pcm = if ix < carried.clauses {
            r.replay_clause(c, start_sentence, false, None);
            if ix + 1 == carried.clauses {
                r.end_replay();
            }
            Vec::new()
        } else {
            r.clause(c, start_sentence)
        };
        start_sentence = c.terminator.is_sentence();
        if sink(&pcm, ix + 1 == clauses.len()) {
            break;
        }
    }
    let marks = (r.word_marks(), r.sentence_marks());
    r.store_globals();
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesize::Synthesizer;
    use crate::test_data;

    #[test]
    fn restoring_globals_from_themselves_returns() {
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let globals = SynthGlobals::default();
            globals.restore(&globals.clone());
            done.send(()).ok();
        });
        let wait = std::time::Duration::from_secs(5);
        assert!(finished.recv_timeout(wait).is_ok());
    }

    #[test]
    fn a_huge_relative_embedded_value_stops_at_the_limit() {
        assert_eq!(apply_embedded(i32::MAX, 0x40, 1, 2000), 2000);
        assert_eq!(apply_embedded(i32::MIN, 0x60, 1, 2000), 0);
    }

    #[test]
    fn a_huge_echo_delay_converts_to_milliseconds() {
        let delay = |echo_delay_samples| {
            wvoice(&VoiceParams {
                echo_delay_samples,
                echo_amp: 50,
                ..VoiceParams::default()
            })
            .echo_delay
        };
        let largest = if cfg!(target_pointer_width = "64") {
            i32::MAX
        } else {
            194_783_097
        };
        assert_eq!((delay(22_050 * 100), delay(usize::MAX)), (100_000, largest));
    }

    type Marks = (Vec<RawEvent>, Vec<usize>, Vec<usize>);

    fn hello_world_events(dir: &Path) -> crate::Result<Marks> {
        let tr = crate::translate::Translator::new("en", Some(dir))?;
        let mut phdata = PhonemeData::load(dir)?;
        crate::translate::select_phoneme_table(&mut phdata, dir, "en")?;
        let codes = tr.translate_to_codes("hello world")?;
        let params = VoiceParams {
            lang: "en".into(),
            data_dir: Some(dir.to_path_buf()),
            ..VoiceParams::default()
        };
        let mut r = Renderer::new(&phdata, dir, &params);
        for c in phlist::split_clauses(&codes) {
            r.clause(&c, true);
        }
        let (_, words, sentences) =
            Synthesizer::new(params).synthesize_codes_with_marks(&codes, &phdata)?;
        Ok((r.events, words, sentences))
    }

    #[test]
    fn the_source_position_carries_to_the_next_call() {
        let Some(dir) = test_data::dir() else {
            return;
        };
        let phdata = PhonemeData::load(&dir).expect("phdata");
        let params = VoiceParams {
            lang: "en".into(),
            data_dir: Some(dir.clone()),
            ..VoiceParams::default()
        };
        let globals = SynthGlobals::default();
        let mut first = Renderer::new(&phdata, &dir, &params).with_globals(&globals);
        first.sourceix = 7;
        first.store_globals();
        assert_eq!(
            Renderer::new(&phdata, &dir, &params)
                .with_globals(&globals)
                .sourceix,
            7
        );
    }

    fn session_chunks(
        synth: &Synthesizer,
        phdata: &PhonemeData,
        clauses: &[ClauseCodes],
        batch: usize,
    ) -> Vec<Vec<i16>> {
        let voices = std::collections::HashMap::new();
        let mut session = synth.clause_session(phdata).expect("data directory");
        let mut chunks = Vec::new();
        for part in clauses.chunks(batch) {
            session.render(part, &voices, &mut |pcm, _| {
                chunks.push(pcm.to_vec());
                false
            });
        }
        chunks
    }

    fn skipped_session_chunks(dir: &Path) -> crate::Result<[Vec<Vec<i16>>; 3]> {
        let tr = crate::translate::Translator::new("en", Some(dir))?;
        let mut phdata = PhonemeData::load(dir)?;
        crate::translate::select_phoneme_table(&mut phdata, dir, "en")?;
        let mut clauses = phlist::split_clauses(&tr.translate_to_codes("hello")?);
        clauses.extend(phlist::split_clauses(&tr.translate_to_codes("world")?));
        let params = VoiceParams {
            lang: "en".into(),
            data_dir: Some(dir.to_path_buf()),
            ..VoiceParams::default()
        };
        let speaking = Synthesizer::new(params.clone());
        let skipping = Synthesizer::new(params).with_unspoken(1);
        Ok([
            session_chunks(&speaking, &phdata, &clauses, 2),
            session_chunks(&skipping, &phdata, &clauses, 2),
            session_chunks(&skipping, &phdata, &clauses, 1),
        ])
    }

    #[test]
    fn a_clause_session_skips_the_unspoken_clauses_across_batches() {
        let Some([speaking, one_batch, two_batches]) = test_data::load(skipped_session_chunks)
        else {
            return;
        };
        assert!(speaking[0].len() > 1 && !speaking[1].is_empty());
        assert!(one_batch[0].is_empty() && !one_batch[1].is_empty());
        assert_eq!(two_batches, one_batch);
    }

    #[test]
    fn hello_world_queues_sentence_then_two_words() {
        let Some((events, words, sentences)) = test_data::load(hello_world_events) else {
            return;
        };
        let kinds: Vec<MarkerKind> = events.iter().map(|e| e.marker.kind).collect();
        assert_eq!(
            kinds,
            [MarkerKind::Sentence, MarkerKind::Word, MarkerKind::Word]
        );
        let samples: Vec<usize> = events.iter().map(|e| e.sample).collect();
        assert_eq!(samples[0], 0);
        assert_eq!(&samples[1..], words.as_slice());
        assert!(sentences.is_empty());
    }
}
