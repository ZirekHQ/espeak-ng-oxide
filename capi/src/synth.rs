//! One synthesis call: read the state, render, and deliver until the text is done.

use std::ffi::{c_int, c_uint, c_void};
use std::sync::atomic::Ordering;

use espeak_ng::synthesize::cgen::{Resumed, SynthGlobals};
use espeak_ng::translate::start::StartAt;
use espeak_ng::translate::LastWord;

use crate::delivery::{deliver, Flow, Target, Trace};
use crate::ops::{self, Job, Rendered};
use crate::ptr::write_out;
use crate::settings::{process_globals, Settings};
use crate::state::{self, with_state, Callbacks, State, CANCEL};
use crate::types::{
    UriCallback, ENS_NOT_INITIALIZED, ENS_NOT_SUPPORTED, ENS_OK, ENS_VOICE_NOT_FOUND, PHONEMES,
    SSML,
};

pub struct Request {
    pub text: String,
    pub flags: c_uint,
    pub start: Option<StartAt>,
}

/// What a synthesis call reads from the library state before it renders.
struct Snapshot {
    settings: Settings,
    buflength_ms: i32,
    uid: c_uint,
    retrieval: bool,
    trace_mode: i32,
    trace_stream: usize,
}

impl Snapshot {
    /// `None` when the library is not initialized.
    fn take(flags: c_uint) -> Option<Self> {
        with_state(|s| Self::read(s, flags))
    }

    /// Takes the next request id and records the phoneme-input flag.
    fn read(s: &mut State, flags: c_uint) -> Self {
        let retrieval = !s.synchronous();
        let uid = if retrieval { s.next_uid } else { 0 };
        s.next_uid += u32::from(retrieval);
        s.settings.phoneme_input = flags & PHONEMES != 0;
        Snapshot {
            settings: s.settings.clone(),
            buflength_ms: s.buflength_ms,
            uid,
            retrieval,
            trace_mode: s.phoneme_trace,
            trace_stream: s.trace_stream,
        }
    }
}

/// The write sequences as a call starts: a callback that advances one made the later write.
#[derive(Clone, Copy)]
struct Written {
    intonation: u64,
    voice: u64,
}

impl Written {
    fn read(settings: &Settings) -> Self {
        Written {
            intonation: settings.intonation_seq,
            voice: settings.voice_seq,
        }
    }

    /// Keeps what the markup of a call left, except where a callback wrote the setting.
    /// `rendered_with` is the `params_seq` the last pass was rendered with, and `stopped` is the
    /// clause the synth callback stopped the call in.
    fn keep_markup_state(
        self,
        s: &mut Settings,
        rendered: &Rendered,
        rendered_with: u64,
        stopped: Option<usize>,
    ) {
        if self.intonation == s.intonation_seq {
            match stopped {
                Some(clause) => ops::keep_tone_flags_through(s, rendered, clause),
                None => ops::keep_tone_flags(s, rendered),
            }
        }
        if self.voice == s.voice_seq {
            let rate_set = s.written_since(rendered_with).rate || CANCEL.load(Ordering::SeqCst);
            ops::keep_markup_voice(s, rendered, rate_set, stopped);
        }
    }
}

struct Session {
    job: Job,
    callbacks: Callbacks,
    trace_mode: i32,
    trace_stream: usize,
}

impl Session {
    fn new(req: Request, snapshot: Snapshot) -> Self {
        Session {
            job: Job {
                settings: snapshot.settings,
                text: req.text,
                flags: req.flags,
                start: req.start,
                buflength_ms: snapshot.buflength_ms,
                carried: Resumed::default(),
            },
            callbacks: state::callbacks(),
            trace_mode: snapshot.trace_mode,
            trace_stream: snapshot.trace_stream,
        }
    }

    fn plain_text(&self) -> bool {
        self.job.flags & SSML == 0
    }

    fn prints_trace(&self) -> bool {
        self.trace_mode & 0xf != 0
    }

    fn wants_lines(&self) -> bool {
        self.prints_trace() || self.callbacks.phoneme.is_some()
    }

    /// Where the audio goes; `None` without a synth callback.
    fn target(&self, uid: c_uint, retrieval: bool, user_data: *mut c_void) -> Option<Target> {
        self.callbacks.synth.map(|callback| Target {
            callback,
            uid,
            user_data,
            retrieval,
            plain_text: self.plain_text(),
        })
    }

    fn replaced_lines(&self, rendered: &Rendered) -> Vec<Vec<String>> {
        let traced = self.trace_mode & crate::phonemes::PHONEMES_TRACE != 0;
        match (&rendered.markup, self.prints_trace()) {
            (Some(markup), true) if traced => markup.replaced.clone(),
            (None, true) => ops::replace_lines(&self.job.settings, &self.job.text, self.trace_mode),
            _ => Vec::new(),
        }
    }

    fn trace(&self, rendered: &Rendered, entering: LastWord) -> Trace {
        let (job, mode) = (&self.job, self.trace_mode);
        let lines = match &rendered.markup {
            Some(markup) => markup.lines.clone(),
            None if self.wants_lines() => {
                ops::phoneme_lines(&job.settings, &job.text, mode, entering)
            }
            None => Vec::new(),
        };
        Trace {
            lines,
            replaced: self.replaced_lines(rendered),
            print: self.prints_trace(),
            stream: self.trace_stream,
            callback: self.callbacks.phoneme,
        }
    }

    /// Renders once and delivers from clause `from`.
    fn pass(
        &self,
        target: Option<&Target>,
        known: &mut Vec<i32>,
        from: usize,
    ) -> espeak_ng::Result<(Rendered, Flow)> {
        #[cfg(test)]
        state::fault::visit();
        let trace_mode = self.wants_lines().then_some(self.trace_mode);
        let entering = process_globals().last_word();
        let rendered = ops::render(&self.job, known, trace_mode)?;
        #[cfg(test)]
        state::fault::visit();
        let trace = self.trace(&rendered, entering);
        let written = self.job.settings.params_seq;
        let mut before = |k: usize| {
            answer_uri_calls(&rendered, known, k, self.callbacks.uri)
                || (parameter_written(written, k, rendered.clauses.len())
                    && spoke_before(&rendered, k))
        };
        let flow = deliver(target, &rendered.clauses, &trace, from, &mut before);
        Ok((rendered, flow))
    }

    fn settle(
        &self,
        rendered: &Rendered,
        known: &[i32],
        clause: usize,
        samples: usize,
    ) -> espeak_ng::Result<()> {
        let total: usize = rendered
            .clauses
            .get(clause)
            .map_or(0, |b| b.iter().map(|x| x.samples.len()).sum());
        ops::settle_after_stop(
            &self.job,
            known,
            clause,
            (samples < total).then_some(samples),
        )
    }

    /// One pass from the state `base`; where to restart, or `None` when done.
    ///
    /// `before` holds the sequences from before the first pass: every pass compares against them,
    /// so a callback write in an earlier pass still counts after a [`Flow::Restart`].
    fn step(
        &self,
        target: Option<&Target>,
        base: &SynthGlobals,
        before: Option<Written>,
        known: &mut Vec<i32>,
        from: usize,
    ) -> espeak_ng::Result<Option<Restart>> {
        let globals = process_globals();
        globals.restore(base);
        let (rendered, flow) = self.pass(target, known, from)?;
        let rendered_with = self.job.settings.params_seq;
        let keep = |stopped| {
            with_state(|s| {
                before.map(|b| {
                    b.keep_markup_state(&mut s.settings, &rendered, rendered_with, stopped)
                })
            })
        };
        match flow {
            Flow::Done => {
                // The final callback runs after the call's voice changes are undone, as in C.
                keep(None);
                Ok(None)
            }
            Flow::Restart(k) => Ok(Some(Restart {
                clause: k,
                samples: prefix_samples(&rendered, k),
            })),
            Flow::Stopped { clause, samples } => {
                // Only the callback's changes are pending here, and `restore` overwrites them.
                let changed = globals.pending_changes();
                globals.restore(base);
                let settled = self.settle(&rendered, known, clause, samples);
                globals.mark_stopped_changes(changed);
                settled?;
                keep(Some(clause));
                Ok(None)
            }
        }
    }

    fn run(&mut self, target: Option<&Target>) -> c_int {
        let mut base = process_globals().snapshot();
        let before = with_state(|s| Written::read(&s.settings));
        let (mut known, mut from) = (Vec::new(), 0);
        loop {
            match self.step(target, &base, before, &mut known, from) {
                Ok(Some(at)) => {
                    from = at.clause;
                    if let Err(e) = self.resume(at, &mut base, &known) {
                        return error_status(&e);
                    }
                }
                Ok(None) => return ENS_OK,
                Err(e) => return error_status(&e),
            }
        }
    }

    /// C reads a parameter a callback wrote for the clauses after the one the callback was in.
    /// Leaves `base` as the state after the clauses before `at`, spoken with the old settings,
    /// and has the next pass speak the rest with the new ones.
    fn resume(
        &mut self,
        at: Restart,
        base: &mut SynthGlobals,
        known: &[i32],
    ) -> espeak_ng::Result<()> {
        let Some(later) = with_state(|s| s.settings.clone()) else {
            return Ok(());
        };
        if later.params_seq == self.job.settings.params_seq {
            return Ok(());
        }
        let written = later.written_since(self.job.settings.params_seq);
        process_globals().restore(base);
        match at.clause.checked_sub(1) {
            Some(last) => ops::settle_after_stop(&self.job, known, last, None)?,
            None if written.rate => self.set_rate_before_speech(),
            None => {}
        }
        *base = process_globals().snapshot();
        self.job.settings.adopt_params(&later);
        self.job.settings.params_seq = later.params_seq;
        self.job.carried = Resumed {
            clauses: at.clause,
            samples: at.samples,
            written: Some(written),
        };
        Ok(())
    }

    /// Applies a rate written before the first clause as if the write preceded this synth call.
    fn set_rate_before_speech(&mut self) {
        process_globals().mark_rate_set();
        self.job.settings.rate_after_voice = true;
    }
}

/// # Safety
/// `uid_out` is null or writable during the call. `user_data` is handed back to the callbacks
/// unread.
pub unsafe fn synthesize(req: Request, uid_out: *mut c_uint, user_data: *mut c_void) -> c_int {
    let Some(snapshot) = Snapshot::take(req.flags) else {
        return ENS_NOT_INITIALIZED;
    };
    let (uid, retrieval) = (snapshot.uid, snapshot.retrieval);
    // SAFETY: `uid_out` is null or the caller's writable unsigned int.
    unsafe { write_out(uid_out, uid) };
    CANCEL.store(false, Ordering::SeqCst);
    let mut session = Session::new(req, snapshot);
    let target = session.target(uid, retrieval, user_data);
    session.run(target.as_ref())
}

/// Call the URI callback for the `<audio>` tags the reader met in clauses up to `k`, as C does
/// while it reads a clause.  The rendering assumed the callback accepts each one; true when one
/// refused, which means the clauses from `k` on must be rendered again.
fn answer_uri_calls(
    rendered: &Rendered,
    known: &mut Vec<i32>,
    k: usize,
    uri: Option<UriCallback>,
) -> bool {
    let (Some(markup), Some(callback)) = (&rendered.markup, uri) else {
        return false;
    };
    while let Some(call) = markup.uri_calls.get(known.len()).filter(|c| c.clause <= k) {
        let reply = ops::call_uri(callback, &call.uri, call.base.as_deref());
        known.push(reply);
        if reply != 0 {
            return true;
        }
    }
    false
}

/// True when the clause before `clause` has audio. C calls the synth callback only with audio,
/// so such a clause is taken to have reached the callback.
fn spoke_before(rendered: &Rendered, clause: usize) -> bool {
    clause
        .checked_sub(1)
        .and_then(|last| rendered.clauses.get(last))
        .is_some_and(|blocks| blocks.iter().any(|b| !b.samples.is_empty()))
}

/// C's `SetParameter` changes what the reader and the synthesizer read for the clauses after the
/// one the callback is in: true when a write came after the rendering and a clause is left.
fn parameter_written(rendered_with: u64, clause: usize, clauses: usize) -> bool {
    let now = with_state(|s| s.settings.params_seq);
    clause < clauses && now.is_some_and(|seq| seq != rendered_with)
}

/// Where a pass hands over to the next: the clause, and the audio of the clauses before it.
struct Restart {
    clause: usize,
    samples: usize,
}

fn prefix_samples(rendered: &Rendered, clause: usize) -> usize {
    rendered
        .clauses
        .iter()
        .take(clause)
        .flatten()
        .map(|block| block.samples.len())
        .sum()
}

fn error_status(e: &espeak_ng::Error) -> c_int {
    match e {
        espeak_ng::Error::VoiceNotFound(_) => ENS_VOICE_NOT_FOUND,
        _ => ENS_NOT_SUPPORTED,
    }
}
