//! The Hocuspanda microphone (#619, lot 5, docs/design/voice.md): the
//! compositor starts `hocus-voice` (built beside the test) against a
//! PipeWire of the test's own, in a fresh short runtime directory, with a
//! fake microphone of the test's: an `Audio/Source` node playing a tape,
//! never the machine's microphones nor the session's PipeWire. The call
//! is `hocus_voice::listen`, linked to the source by itself as an
//! application's stream would be by a session manager.
//!
//! One test, the source's path from end to end: the microphone it would
//! read said (a meeting's transcription records that one), and read only
//! while the source is; Telle quelle gives the samples as they are, within
//! a quantum; then, changed live, Sans bruit takes the noise out of a noisy
//! reading, Panda and Grave move a vowel's pitch by their ratios. A
//! quantum the graph loses on the way, on a machine too busy to run it in
//! time, moves what the call hears after it, and is followed (#880). The
//! voices' arithmetic and their time on the processor: `hocus-voice`'s
//! unit tests. Another: the ports set up again, as a session manager does
//! (#911), the microphone is linked again.

use crate::common;
use crate::sharing::Pipewire;

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use common::wait;
use hocus_compositor::{Config, Headless, HeadlessConfig, RendererChoice};
use hocus_link::Voice;

const RATE: usize = 48_000;
const MIC: &str = "hocus-test-mic";

/// What the fake microphone plays: a tape from its start, or silence with
/// a click when asked.
#[derive(Default)]
struct Deck {
    tape: Vec<f32>,
    at: usize,
    /// A click asked, its height: the next quantum starts with one.
    click: Option<f32>,
    /// The clicks that went: their heights, and the graph's time of the
    /// cycle each went in (`pw_time.now`, nanoseconds).
    clicked: Vec<(f32, i64)>,
}

/// The fake microphone: a source node on `remote`, as PipeWire's would be,
/// playing its deck while something reads it.
pub(crate) struct FakeMic {
    deck: Arc<Mutex<Deck>>,
    streaming: Arc<AtomicBool>,
    quit: pipewire::channel::Sender<()>,
}

impl Drop for FakeMic {
    fn drop(&mut self) {
        let _ = self.quit.send(());
    }
}

impl FakeMic {
    pub(crate) fn play(&self, tape: Vec<f32>) {
        let mut deck = self.deck.lock().unwrap_or_else(PoisonError::into_inner);
        deck.tape = tape;
        deck.at = 0;
    }

    /// A click `height` high, told from the others by it.
    fn click(&self, height: f32) {
        self.deck
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .click = Some(height);
    }

    /// When the click `height` high went, if it did.
    fn clicked(&self, height: f32) -> Option<i64> {
        at_height(
            &self
                .deck
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clicked,
            height,
        )
    }

    fn streams(&self) -> bool {
        self.streaming.load(Ordering::SeqCst)
    }
}

pub(crate) fn fake_mic(remote: &std::path::Path) -> FakeMic {
    use pipewire as pw;
    use pw::spa;
    let deck = Arc::new(Mutex::new(Deck::default()));
    let streaming = Arc::new(AtomicBool::new(false));
    let (quit, quitting) = pw::channel::channel::<()>();
    let remote = remote.to_string_lossy().into_owned();
    let (playing, flag) = (deck.clone(), streaming.clone());
    std::thread::spawn(move || -> Result<(), pw::Error> {
        pw::init();
        let mainloop = pw::main_loop::MainLoopRc::new(None)?;
        let context = pw::context::ContextRc::new(&mainloop, None)?;
        let core = context.connect_rc(Some(pw::properties::properties! {
            *pw::keys::REMOTE_NAME => remote,
        }))?;
        let stream = pw::stream::StreamRc::new(
            core,
            MIC,
            pw::properties::properties! {
                *pw::keys::MEDIA_CLASS => "Audio/Source",
                *pw::keys::NODE_NAME => MIC,
                *pw::keys::NODE_DESCRIPTION => "Micro de test",
                "adapter.auto-port-config" => "{ mode = dsp monitor = false position = preserve }",
            },
        )?;
        let on = flag.clone();
        let _listener = stream
            .add_local_listener::<()>()
            .state_changed(move |_, _, _, new| {
                on.store(new == pw::stream::StreamState::Streaming, Ordering::SeqCst);
            })
            .process(move |stream, _| {
                let Some(mut buffer) = stream.dequeue_buffer() else {
                    return;
                };
                let mut deck = playing.lock().unwrap_or_else(PoisonError::into_inner);
                let mut first = true;
                hocus_voice::serve::samples_out(&mut buffer, |out| {
                    for o in out.iter_mut() {
                        *o = if deck.tape.is_empty() {
                            0.0
                        } else {
                            let v = deck.tape[deck.at % deck.tape.len()];
                            deck.at += 1;
                            v
                        };
                    }
                    if first && let Some(height) = deck.click.take() {
                        out[0] = height;
                        let now = stream.time().map_or(0, |t| t.now());
                        deck.clicked.push((height, now));
                    }
                    first = false;
                });
            })
            .register()?;
        let pod = hocus_voice::serve::format_pod();
        let Some(pod) = spa::pod::Pod::from_bytes(&pod) else {
            return Err(pw::Error::CreationFailed);
        };
        stream.connect(
            spa::utils::Direction::Output,
            None,
            // In the cycle, as a microphone's driver plays: the click goes
            // out in the cycle whose time it reads, however late the loop.
            pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
            &mut [pod],
        )?;
        let weak = mainloop.downgrade();
        let _quit = quitting.attach(mainloop.loop_(), move |()| {
            if let Some(mainloop) = weak.upgrade() {
                mainloop.quit();
            }
        });
        mainloop.run();
        flag.store(false, Ordering::SeqCst);
        Ok(())
    });
    FakeMic {
        deck,
        streaming,
        quit,
    }
}

/// What the call heard, and the clicks it heard: their heights, and the
/// graph's time of their samples, nanoseconds.
#[derive(Default)]
struct Heard {
    samples: Vec<f32>,
    clicks: Vec<(f32, i64)>,
}

/// When the click `height` high was, among `clicks`.
fn at_height(clicks: &[(f32, i64)], height: f32) -> Option<i64> {
    clicks
        .iter()
        .find(|(h, _)| (h - height).abs() < 1e-6)
        .map(|(_, at)| *at)
}

/// The call: a reader of the Hocuspanda source, as an application's.
pub(crate) struct Call {
    _listener: hocus_voice::listen::Listener,
    heard: Arc<Mutex<Heard>>,
}

impl Call {
    pub(crate) fn start(remote: &std::path::Path) -> anyhow::Result<Self> {
        let heard = Arc::new(Mutex::new(Heard::default()));
        let into = heard.clone();
        let listener = hocus_voice::listen::start_as(
            Some(remote.to_owned()),
            ("hocus-test-call", "Visio"),
            move |samples, now| {
                let mut heard = into.lock().unwrap_or_else(PoisonError::into_inner);
                // One a quantum at most: the clicks go a quantum apart at
                // the least.
                if let Some((at, s)) = samples.iter().enumerate().find(|(_, s)| s.abs() > 0.5) {
                    // When its sample was: the cycle's time plus its place.
                    let when = now + (at as i64 * 1_000_000_000) / RATE as i64;
                    heard.clicks.push((*s, when));
                }
                heard.samples.extend_from_slice(samples);
            },
        )
        .ok_or_else(|| anyhow::anyhow!("no call"))?;
        Ok(Self {
            _listener: listener,
            heard,
        })
    }

    fn take(&self) -> Vec<f32> {
        std::mem::take(
            &mut self
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .samples,
        )
    }

    fn len(&self) -> usize {
        self.heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .samples
            .len()
    }

    /// The speech's loud samples heard before the clicks, forgotten.
    fn forget_clicks(&self) {
        self.heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clicks
            .clear();
    }

    /// When it heard the click `height` high, if it did.
    fn click(&self, height: f32) -> Option<i64> {
        at_height(
            &self
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clicks,
            height,
        )
    }
}

struct Bed {
    hp: Headless,
    mic: FakeMic,
    pipewire: Pipewire,
    config: Config,
}

fn start() -> anyhow::Result<Bed> {
    let program = common::voice_program();
    if !std::process::Command::new("sh")
        .args(["-c", "command -v pipewire"])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        common::missing("pipewire");
    }
    let pipewire = Pipewire::start("unix:path=/nonexistent")?;
    let mic = fake_mic(&pipewire.socket);
    let mut config = Config {
        plain_background: true,
        pipewire_remote: Some(pipewire.socket.clone()),
        voice_program: Some(program),
        ..Config::default()
    };
    config.voice.effect = Voice::AsItIs;
    config.keyboard.layouts = vec!["us".to_owned()];
    let hp = Headless::start_with(
        HeadlessConfig {
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config.clone(),
    )?;
    Ok(Bed {
        hp,
        mic,
        pipewire,
        config,
    })
}

impl Bed {
    /// Runs until `done`, or fails saying `what`.
    fn until(
        &mut self,
        within: Duration,
        what: &str,
        mut done: impl FnMut(&mut Self) -> bool,
    ) -> anyhow::Result<()> {
        let start = Instant::now();
        while start.elapsed() < within {
            if done(self) {
                return Ok(());
            }
            wait(&mut self.hp, Duration::from_millis(20))?;
        }
        anyhow::bail!("{what}: {:?}", self.hp.voice())
    }

    /// `voice` from now on, as the file would say it; what the call
    /// heard of it, `seconds` long, the change's fade over.
    fn hear(
        &mut self,
        call: &Call,
        voice: Voice,
        tape: Vec<f32>,
        seconds: f32,
    ) -> anyhow::Result<Vec<f32>> {
        self.config.voice.effect = voice;
        self.hp.reconfigure(self.config.clone());
        // Sans bruit's models are read when it is asked; then the fade.
        if voice != Voice::AsItIs {
            self.until(Duration::from_secs(30), "the voice not made", |bed| {
                bed.hp.voice_made() == Some(voice)
            })?;
        }
        wait(&mut self.hp, Duration::from_millis(500))?;
        // What the call heard before, forgotten before the tape plays, not
        // after: on a loaded machine the tape's start was heard in between
        // and forgotten with the rest, and the first sound heard came
        // before the tape's own ("attempt to subtract with overflow").
        call.take();
        self.mic.play(tape);
        let want = (seconds * RATE as f32) as usize;
        self.until(Duration::from_secs(30), "the call heard too little", |_| {
            call.len() >= want
        })?;
        Ok(call.take())
    }
}

/// The lag of `heard` after `tape` from `from` on, if it has one there:
/// at the first tenth of a second of the tape there on that is what was
/// heard somewhere within half a second either way (1 - ρ² a tenth or
/// less; chance places a tenth of a second of speech nowhere that near).
/// Not where the correlation over the tape's first second is largest: on
/// a loaded machine the graph loses quanta within it (2,700 samples once,
/// #1044), so that no lag holds for all of it, and a loud place far off
/// won (0.7 s).
fn lag(tape: &[f32], heard: &[f32], from: usize) -> Option<isize> {
    let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
    let len = RATE / 10;
    let rest = tape.get(from..)?;
    let speaks = 0.1 * energy(rest) * len as f32 / rest.len().max(1) as f32;
    (from..tape.len().saturating_sub(len))
        .step_by(len)
        .filter(|t| energy(&tape[*t..t + len]) > speaks)
        .find_map(|t| {
            let window = &tape[t..t + len];
            let apart = |lag: isize| -> Option<f32> {
                let h = usize::try_from(t as isize + lag).ok()?;
                let h = heard.get(h..h + len)?;
                let c: f32 = window.iter().zip(h).map(|(a, b)| a * b).sum();
                Some(1.0 - c * c.abs() / (energy(window) * energy(h)).max(1e-12))
            };
            let half = RATE as isize / 2;
            (-half..=half)
                .filter_map(|l| apart(l).map(|d| (d, l)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(d, _)| *d <= 0.1)
                .map(|(_, l)| l)
        })
}

/// A run of samples that places what was heard in the tape: 64 (1.3 ms).
const RUN: usize = 64;
/// The windows the SI-SNR follows the lag by: 50 ms.
const WINDOW: usize = RATE / 20;

/// Each sample of `heard` from `at` on against `tape`'s from its start:
/// the largest difference, how many samples were the tape's, and how many
/// times the call's place in the tape moved. A machine too busy to run
/// the graph in time (no real-time scheduling, every core taken: CI's)
/// loses quanta on the way, between the fake microphone, the voice and
/// the call, and the voice says silence for those it was not given
/// (#880): what follows comes earlier or later, which no voice does. So
/// the silence it says is skipped, and a sample that is not the tape's
/// where the one before was is looked for anywhere in it, by the run it
/// starts; one that is the tape's nowhere is the voice's doing.
fn as_it_was(tape: &[f32], heard: &[f32], at: usize) -> (f32, usize, usize) {
    let (mut offset, mut worst, mut same, mut moved) = (at as isize, 0f32, 0, 0);
    let same_at = |h: usize, t: usize| {
        (0..RUN).all(|i| {
            heard
                .get(h + i)
                .zip(tape.get(t + i))
                .is_some_and(|(a, b)| (a - b).abs() < 1e-5)
        })
    };
    for (h, x) in heard.iter().enumerate().skip(at) {
        if *x == 0.0 {
            continue;
        }
        let d = usize::try_from(h as isize - offset)
            .ok()
            .and_then(|t| tape.get(t))
            .map_or(f32::INFINITY, |t| (x - t).abs());
        if d < 1e-5 {
            same += 1;
            continue;
        }
        match (0..tape.len()).find(|t| same_at(h, *t)) {
            Some(t) => {
                offset = h as isize - t as isize;
                same += 1;
                moved += 1;
            }
            // The tape's end, or the voice's doing.
            None if h + RUN > heard.len() => break,
            None => worst = worst.max(d),
        }
    }
    (worst, same, moved)
}

/// What the graph loses or adds at a time, on a machine too busy to run
/// it in time: a quantum, 256 samples (the streams' `node.latency`).
const QUANTUM: isize = 256;

/// `heard` along `tape[from..]`, 50 ms at a time: where the windows kept
/// start in the tape, what was heard of them in a row, and how many times
/// the lag moved.
///
/// Each window is read at the lag the one before had. Where the voice
/// speaks and what is heard there is not the tape's (scaled: 1 - ρ² over
/// a tenth), the lag moves by a whole number of quanta either way, 24 at
/// most (128 ms), to where it is the tape's (a tenth or less) and half as
/// far or less: a graph that ran the microphone's node and not the
/// voice's loses that quantum, and one that ran the source's and not the
/// microphone's says a quantum of silence; nothing else moves it, and a
/// place that matches a window anywhere else is chance (a voiced window
/// matches some place in a quarter of a second at 0.2 to 0.4, #1044).
/// Left out: a window that is the tape's at no lag near (over a half),
/// the windows not the tape's just before a move (the voice made them of
/// a reading cut there, #880), and one where the voice said silence for
/// quanta it was not given (a run of zeros where the tape speaks).
fn follow(
    tape: &[f32],
    heard: &[f32],
    mut lag: isize,
    from: usize,
) -> (Vec<usize>, Vec<f32>, usize) {
    const MOST_MOVED: isize = 24;
    let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
    let rest = tape.get(from..).unwrap_or_default();
    let speaks = 0.1 * energy(rest) * WINDOW as f32 / rest.len().max(1) as f32;
    let mut moved = 0;
    // The windows kept: where, at what lag, and how far from the tape.
    let mut kept: Vec<(usize, isize, f32)> = Vec::new();
    let mut t = from;
    while t + WINDOW <= tape.len() {
        let window = &tape[t..t + WINDOW];
        let at = |l: isize| {
            let h = usize::try_from(t as isize + l).ok()?;
            heard.get(h..h + WINDOW)
        };
        let apart = |l: isize| {
            at(l).map(|w| {
                let c: f32 = window.iter().zip(w).map(|(a, b)| a * b).sum();
                1.0 - c * c.abs() / (energy(window) * energy(w)).max(1e-12)
            })
        };
        let Some(mut d) = apart(lag) else {
            break;
        };
        let speaking = energy(window) > speaks;
        if speaking && d > 0.1 {
            let best = (-MOST_MOVED..=MOST_MOVED)
                .filter(|k| *k != 0)
                .filter_map(|k| apart(lag + k * QUANTUM).map(|d| (d, lag + k * QUANTUM)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((best, there)) = best
                && best <= 0.1
                && best <= 0.5 * d
            {
                (d, lag) = (best, there);
                moved += 1;
                // Those not the tape's since the last that was: the voice
                // made them of the reading cut.
                while kept.last().is_some_and(|(_, _, d)| *d > 0.1) {
                    kept.pop();
                }
            } else if d > 0.5 {
                t += WINDOW;
                continue;
            }
        }
        let w = at(lag).unwrap_or_default();
        let gap = w.windows(RUN).any(|r| r.iter().all(|v| *v == 0.0));
        if !(speaking && gap) {
            kept.push((t, lag, if speaking { d } else { 0.0 }));
        }
        t += WINDOW;
    }
    let heard_out = kept
        .iter()
        .flat_map(|(t, l, _)| {
            let h = (*t as isize + l) as usize;
            heard[h..h + WINDOW].iter().copied()
        })
        .collect();
    (kept.iter().map(|(t, _, _)| *t).collect(), heard_out, moved)
}

/// The fundamental `x` holds, hertz: the median of [`pitch`] over its
/// windows, one after the other. A cycle the graph could not finish in
/// time on a loaded machine makes the call hear a quantum of silence, or
/// lose one (the lag moves, as Sans bruit's reading follows): one in the
/// 68 ms [`pitch`] reads leaves it no period (#1029: 40 Hz, its floor),
/// one window out of many changes no median.
fn pitch_held(x: &[f32]) -> f32 {
    let mut pitches: Vec<f32> = x
        .as_chunks::<PITCH_READ>()
        .0
        .iter()
        .map(|w| pitch(w))
        .collect();
    pitches.sort_by(f32::total_cmp);
    pitches[pitches.len() / 2]
}

/// What [`pitch`] reads: its window, and the longest period after it.
const PITCH_READ: usize = 2048 + RATE / 40 + 1;

/// The fundamental of `x` by YIN, hertz.
fn pitch(x: &[f32]) -> f32 {
    let (min, max) = (RATE / 500, RATE / 40);
    let w = 2048;
    let d: Vec<f32> = (0..=max)
        .map(|tau| (0..w).map(|i| (x[i] - x[i + tau]).powi(2)).sum())
        .collect();
    let mut sum = 0.0;
    let cmnd: Vec<f32> = d
        .iter()
        .enumerate()
        .map(|(tau, v)| {
            if tau == 0 {
                return 1.0;
            }
            sum += v;
            v * tau as f32 / sum.max(1e-12)
        })
        .collect();
    let mut tau = min;
    while tau < max && cmnd[tau] >= 0.15 {
        tau += 1;
    }
    while tau + 1 < max && cmnd[tau + 1] < cmnd[tau] {
        tau += 1;
    }
    RATE as f32 / tau as f32
}

/// A vowel ("a") at `f0`: a pulse a period, through three formants.
fn vowel(f0: f32, len: usize) -> Vec<f32> {
    let period = RATE as f32 / f0;
    let mut out = vec![0f32; len];
    for (hz, bw, g) in [
        (730.0, 90.0, 1.0),
        (1090.0, 110.0, 0.5),
        (2440.0, 170.0, 0.25),
    ] {
        let r = (-std::f32::consts::PI * bw / RATE as f32).exp();
        let c = 2.0 * r * (2.0 * std::f32::consts::PI * hz / RATE as f32).cos();
        let (mut y1, mut y2) = (0f32, 0f32);
        for (i, o) in out.iter_mut().enumerate() {
            let phase = (i as f32 / period).fract();
            let x = if phase < 0.4 {
                (std::f32::consts::PI * phase / 0.4).sin().powi(2)
            } else {
                0.0
            };
            let y = (1.0 - r) * x + c * y1 - r * r * y2;
            y2 = y1;
            y1 = y;
            *o += g * y;
        }
    }
    let peak = out.iter().fold(0f32, |m, v| m.max(v.abs()));
    out.iter().map(|v| v * 0.3 / peak).collect()
}

/// A white noise of fixed seed, `rms` strong.
fn noise(len: usize, rms: f32) -> Vec<f32> {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * rms * 3f32.sqrt()
        })
        .collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// The scale-invariant SNR of `estimate` against `clean`, dB.
fn si_snr(clean: &[f32], estimate: &[f32]) -> f32 {
    let dot: f32 = clean.iter().zip(estimate).map(|(c, e)| c * e).sum();
    let energy: f32 = clean.iter().map(|c| c * c).sum();
    let scale = dot / energy.max(1e-12);
    let (mut target, mut error) = (0f32, 0f32);
    for (c, e) in clean.iter().zip(estimate) {
        let t = scale * c;
        target += t * t;
        error += (e - t) * (e - t);
    }
    10.0 * (target / error.max(1e-12)).log10()
}

#[test]
fn the_call_hears_the_microphone_through_the_voice_and_it_is_read_only_meanwhile()
-> anyhow::Result<()> {
    let mut bed = start()?;
    let speech = hocus_voice::wav::test_speech();
    // On the graph, the microphone it would read said: what a meeting's
    // transcription records, never the Hocuspanda one.
    bed.until(Duration::from_secs(20), "not on the graph", |bed| {
        let (ready, _, mic) = bed.hp.voice();
        ready && mic.as_deref() == Some(MIC)
    })?;
    // Unread: the microphone is not read.
    let unread = Instant::now();
    while unread.elapsed() < Duration::from_secs(2) {
        wait(&mut bed.hp, Duration::from_millis(50))?;
        anyhow::ensure!(!bed.mic.streams(), "the microphone is read for nothing");
    }

    // A call reads it: the microphone too, and the call hears it as it is.
    let call = Call::start(&bed.pipewire.socket)?;
    bed.until(Duration::from_secs(10), "not read", |bed| {
        bed.hp.voice().1 && bed.mic.streams()
    })?;
    let heard = bed.hear(&call, Voice::AsItIs, speech.clone(), 2.5)?;
    let first = |x: &[f32]| x.iter().position(|s| s.abs() > 0.01).unwrap_or(0);
    let at = first(&heard)
        .checked_sub(first(&speech))
        .ok_or_else(|| anyhow::anyhow!("the call missed the tape's start"))?;
    let (worst, same, moved) = as_it_was(&speech, &heard, at);
    eprintln!("Telle quelle: {same} samples as they were, the place moved {moved} times");
    assert!(worst < 1e-5, "Telle quelle changed the samples by {worst}");
    assert!(same >= RATE, "only {same} samples heard as they were");

    // Its delay: clicks from the microphone, heard by the call, in the
    // graph's time (the cycles' times), not when a busy machine gets round
    // to the test's threads (#982): Telle quelle adds nothing, and the
    // queue between the microphone's quantum and the source's keeps one
    // quantum at most (docs/design/voice.md, "Each quantum"). A cycle the
    // graph could not finish in time, on a loaded machine, is dropped
    // whole, a click in it with it (#995: a thread held 50 ms in it loses
    // the click, and the next ones come a quantum late as before): each
    // click has its own height, and one lost is clicked again.
    bed.mic.play(Vec::new());
    call.forget_clicks();
    let (mut heard, mut lost, mut worst) = (0, 0, 0);
    for n in 0..20 {
        let height = 0.52 + 0.02 * n as f32;
        bed.mic.click(height);
        let started = Instant::now();
        while call.click(height).is_none() && started.elapsed() < Duration::from_secs(2) {
            wait(&mut bed.hp, Duration::from_millis(20))?;
        }
        let (Some(went), Some(came)) = (bed.mic.clicked(height), call.click(height)) else {
            lost += 1;
            continue;
        };
        anyhow::ensure!(came >= went, "the click heard {} ns early", went - came);
        worst = worst.max(came - went);
        heard += 1;
        if heard == 5 {
            break;
        }
        wait(&mut bed.hp, Duration::from_millis(200))?;
    }
    eprintln!(
        "Telle quelle: {heard} clicks heard, {lost} lost, at most {:.2} ms from the microphone to the call",
        worst as f64 / 1e6
    );
    anyhow::ensure!(heard == 5, "{heard} clicks heard, {lost} lost");
    // A quantum: 256 samples (the streams' `node.latency`), within the
    // nanosecond the cycles' times are rounded to.
    let quantum = 256 * 1_000_000_000 / RATE as i64;
    assert!(
        worst <= quantum + 1,
        "{worst} ns, over a quantum's {quantum}"
    );

    // Sans bruit, chosen while the call reads: a reading under a white
    // noise 5 dB down comes out with the noise taken out.
    let hiss = noise(speech.len(), rms(&speech) * 10f32.powf(-5.0 / 20.0));
    let noisy: Vec<f32> = speech.iter().zip(&hiss).map(|(s, n)| s + n).collect();
    let heard = bed.hear(&call, Voice::Quiet, noisy.clone(), 3.0)?;
    let at = lag(&speech, &heard, RATE)
        .ok_or_else(|| anyhow::anyhow!("Sans bruit: nothing heard is the tape's"))?;
    let (kept, heard, moved) = follow(&speech, &heard, at, RATE);
    anyhow::ensure!(heard.len() >= RATE, "{} samples followed", heard.len());
    // The same windows of the tape, and of the noisy reading.
    let of = |x: &[f32]| -> Vec<f32> {
        kept.iter()
            .flat_map(|t| &x[*t..t + WINDOW])
            .copied()
            .collect()
    };
    let said = of(&speech);
    let before = si_snr(&said, &of(&noisy));
    let after = si_snr(&said, &heard);
    eprintln!(
        "Sans bruit: SI-SNR {before:.1} dB in, {after:.1} dB heard, the lag moved {moved} times"
    );
    assert!(after - before > 6.0, "{before:.1} dB to {after:.1} dB");

    // Panda and Grave move a vowel's pitch: a fifth up, an octave down.
    let sung = vowel(140.0, 3 * RATE);
    for (voice, want) in [(Voice::Panda, 210.0), (Voice::Deep, 70.0)] {
        let heard = bed.hear(&call, voice, sung.clone(), 1.5)?;
        let got = pitch_held(&heard[heard.len() - RATE..]);
        eprintln!("{voice:?}: {got:.1} Hz heard, {want} wanted");
        assert!((got / want - 1.0).abs() < 0.03, "{voice:?}: {got} Hz");
    }

    // The call goes: so does the microphone.
    drop(call);
    bed.until(
        Duration::from_secs(10),
        "the microphone is still read",
        |bed| !bed.mic.streams() && !bed.hp.voice().1,
    )?;
    Ok(())
}

/// A session manager sets each node's ports up again once it is on the
/// graph: WirePlumber does, for the voice's stream, a few milliseconds
/// after the voice linked it to the microphone (its ports made again, a
/// monitor port with them), and the link goes with the old ports. The
/// voice links the microphone again: the call hears it again (#911:
/// silent, never linked again).
#[test]
fn the_microphone_is_linked_again_when_its_ports_are_set_up_again() -> anyhow::Result<()> {
    let mut bed = start()?;
    bed.until(Duration::from_secs(20), "not on the graph", |bed| {
        let (ready, _, mic) = bed.hp.voice();
        ready && mic.as_deref() == Some(MIC)
    })?;
    let call = Call::start(&bed.pipewire.socket)?;
    bed.until(Duration::from_secs(10), "not read", |bed| {
        bed.hp.voice().1 && bed.mic.streams()
    })?;
    let tape = vowel(140.0, RATE);
    let heard = bed.hear(&call, Voice::AsItIs, tape.clone(), 0.5)?;
    anyhow::ensure!(rms(&heard) > 0.01, "the call hears nothing");

    set_up_again(&bed.pipewire.socket, hocus_link::voice::VOICE_INPUT_NODE)?;
    let heard = bed.hear(&call, Voice::AsItIs, tape, 1.0)?;
    let last = &heard[heard.len() / 2..];
    anyhow::ensure!(
        rms(last) > 0.01,
        "the call hears nothing once the stream's ports are set up again ({})",
        rms(last)
    );
    Ok(())
}

/// The input stream `node`'s ports set up again as WirePlumber's audio
/// adapter does: the node suspended, then in DSP mode, mono, with a
/// monitor port. A node that runs keeps its ports, and WirePlumber's
/// comes in the milliseconds before the link to it runs: here, the links
/// to it are undone first, in the same go.
fn set_up_again(remote: &std::path::Path, node: &'static str) -> anyhow::Result<()> {
    use pipewire as pw;
    use pw::spa::node::command::{NodeCommand, NodeCommandId};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    #[derive(Default)]
    struct Seen {
        node: Option<(u32, pw::node::Node)>,
        /// Each link, and the node it goes into.
        links: Vec<(u32, u32)>,
        listed: Option<i32>,
        done: Option<i32>,
    }

    let pod = port_config()?;
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(Some(pw::properties::properties! {
        *pw::keys::REMOTE_NAME => remote.to_string_lossy().into_owned(),
    }))?;
    let registry = core.get_registry_rc()?;
    let seen = Rc::new(RefCell::new(Seen::default()));
    let (binder, seeing) = (registry.clone(), seen.clone());
    let _registry = registry
        .add_listener_local()
        .global(move |global| {
            let Some(props) = global.props else {
                return;
            };
            let mut seen = seeing.borrow_mut();
            match global.type_ {
                pw::types::ObjectType::Node if props.get("node.name") == Some(node) => {
                    if let Ok(proxy) = binder.bind::<pw::node::Node, _>(global) {
                        seen.node = Some((global.id, proxy));
                    }
                }
                pw::types::ObjectType::Link => {
                    if let Some(to) = props.get("link.input.node").and_then(|n| n.parse().ok()) {
                        seen.links.push((global.id, to));
                    }
                }
                _ => {}
            }
        })
        .register();
    seen.borrow_mut().listed = Some(core.sync(0)?.seq());
    let finished = Rc::new(Cell::new(false));
    let (quit, done, undoing, syncing, setting) = (
        mainloop.downgrade(),
        finished.clone(),
        registry.clone(),
        core.clone(),
        seen.clone(),
    );
    let _done = core
        .add_listener_local()
        .done(move |id, answered| {
            if id != pw::core::PW_ID_CORE {
                return;
            }
            let mut seen = setting.borrow_mut();
            if seen.listed == Some(answered.seq()) {
                let Some((id, proxy)) = &seen.node else {
                    return;
                };
                for (link, _) in seen.links.iter().filter(|(_, to)| to == id) {
                    let _ = undoing.destroy_global(*link);
                }
                proxy.send_command(&NodeCommand::new(NodeCommandId::SUSPEND));
                if let Some(param) = pw::spa::pod::Pod::from_bytes(&pod) {
                    proxy.set_param(pw::spa::param::ParamType::PortConfig, 0, param);
                }
                seen.done = syncing.sync(0).ok().map(|s| s.seq());
            } else if seen.done == Some(answered.seq()) {
                done.set(true);
                if let Some(mainloop) = quit.upgrade() {
                    mainloop.quit();
                }
            }
        })
        .register();
    let quit = mainloop.downgrade();
    let timer = mainloop.loop_().add_timer(move |_| {
        if let Some(mainloop) = quit.upgrade() {
            mainloop.quit();
        }
    });
    let _ = timer.update_timer(Some(Duration::from_secs(10)), None);
    mainloop.run();
    anyhow::ensure!(finished.get(), "{node}'s ports were not set up again");
    Ok(())
}

/// A `PortConfig` for an input in DSP mode, 48 kHz, mono, with a monitor
/// port: WirePlumber's.
fn port_config() -> anyhow::Result<Vec<u8>> {
    use pipewire::spa::{
        self,
        param::{
            ParamType,
            audio::{AudioFormat, AudioInfoRaw, MAX_CHANNELS},
        },
        pod::{Object, Property, PropertyFlags, Value},
        sys,
        utils::{Id, SpaTypes},
    };
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::F32P);
    info.set_rate(RATE as u32);
    info.set_channels(1);
    let mut position = [0; MAX_CHANNELS];
    position[0] = sys::SPA_AUDIO_CHANNEL_MONO;
    info.set_position(position);
    let format = Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::Format.as_raw(),
        properties: info.into(),
    };
    let property = |key, value| Property {
        key,
        flags: PropertyFlags::empty(),
        value,
    };
    let config = Object {
        type_: SpaTypes::ObjectParamPortConfig.as_raw(),
        id: ParamType::PortConfig.as_raw(),
        properties: vec![
            property(
                sys::SPA_PARAM_PORT_CONFIG_direction,
                Value::Id(Id(sys::SPA_DIRECTION_INPUT)),
            ),
            property(
                sys::SPA_PARAM_PORT_CONFIG_mode,
                Value::Id(Id(sys::SPA_PARAM_PORT_CONFIG_MODE_dsp)),
            ),
            property(sys::SPA_PARAM_PORT_CONFIG_monitor, Value::Bool(true)),
            property(sys::SPA_PARAM_PORT_CONFIG_format, Value::Object(format)),
        ],
    };
    let (cursor, _) = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &Value::Object(config),
    )
    .map_err(|err| anyhow::anyhow!("a PortConfig: {err:?}"))?;
    Ok(cursor.into_inner())
}

// --- The window's Voix tab, with the real shell ------------------------------

/// The microphone's tile opens the window on Voix, Sans bruit chosen (the
/// default); Robot's tile writes `[voice] effect = "robot"`, shown chosen
/// at once.
#[test]
fn the_microphone_s_tile_opens_voix_and_its_tiles_write_the_voice() -> anyhow::Result<()> {
    let mut bed = crate::camera::WindowBed::start_with_voice("", "1600x1000")?;
    let window = bed.open_on_microphone()?;
    bed.logged(
        "the camera's window shows it",
        &[
            "Utilisée par Visio",
            "| Voix (dots: Image, Voix, Réactions)",
            "[ ] Telle quelle, [x] Sans bruit, [ ] Studio, [ ] Panda, [ ] Robot, [ ] Grave",
            "Sans bruit : clavier, ventilateur, rue : retirés",
        ],
    )?;
    bed.tile(window, 4)?;
    bed.written(|t| t.contains("[voice]") && t.contains("effect = \"robot\""))?;
    bed.logged(
        "the camera's window shows it",
        &["[x] Robot", "Robot : métallique"],
    )?;
    Ok(())
}

/// The pull request's screenshots of the Voix tab (#619, lot 5), at
/// 2560 × 1600 at scale 2, the shell on the CPU: opened from the
/// microphone's tile, Sans bruit, then Panda; the sign's microphone tile
/// and its violet dot. Written to `$HOCUS_SHOTS` when it names a folder.
/// Run by hand (`--run-ignored only`).
#[test]
#[ignore = "writes the pull request's screenshots"]
fn screenshots_of_the_voix_tab() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    std::fs::create_dir_all(&out)?;
    let mut bed = crate::camera::WindowBed::start_with_voice("", "2560x1600@2")?;
    let window = bed.open_on_microphone()?;
    bed.logged("the camera's preview shows a frame", &[])?;
    wait(&mut bed.hp, Duration::from_secs(2))?;
    let around =
        |r: hocus_compositor::model::Rect| (r.x - 16, r.y - 16, r.width + 32, r.height + 32);
    bed.shoot(&out, "voice-window-quiet.png", around(window), 2)?;
    bed.tile(window, 3)?;
    bed.logged("the camera's window shows it", &["[x] Panda"])?;
    wait(&mut bed.hp, Duration::from_secs(1))?;
    bed.shoot(&out, "voice-window-panda.png", around(window), 2)?;
    bed.tile(window, 0)?;
    bed.logged("the camera's window shows it", &["[x] Telle quelle"])?;
    wait(&mut bed.hp, Duration::from_secs(1))?;
    bed.shoot(&out, "voice-window-as-it-is.png", around(window), 2)?;
    bed.tile(window, 5)?;
    bed.logged("the camera's window shows it", &["[x] Grave"])?;
    wait(&mut bed.hp, Duration::from_secs(1))?;
    let sign = common::drawn(&mut bed.hp, hocus_link::IN_USE_NAMESPACE)?[0].1;
    bed.shoot(
        &out,
        "voice-microphone-tile-dot.png",
        (sign.x - 40, sign.y - 30, sign.width + 80, sign.height + 60),
        2,
    )?;
    Ok(())
}
