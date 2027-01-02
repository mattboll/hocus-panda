//! The source on PipeWire, on PipeWire's loop (this program's main
//! thread).
//!
//! - **The source** ("Hocuspanda", `Video/Source`, `media.role = Camera`):
//!   always on the graph, a driver (it sends a frame as the camera gives
//!   one). Its stream streams while a reader is linked to it, and only
//!   then.
//! - **The real camera** is read while the source streams, and only then:
//!   a stream of this program's, linked by the program itself to the
//!   camera's node (no session manager links it: it must never read its
//!   own source). The camera: PipeWire's video sources that are not this
//!   one nor a screen cast, an infrared one last. It goes when the source
//!   stops streaming, and with it the GPU's work: nothing runs while
//!   nothing reads. Without a camera, a dark frame twice a second, with
//!   the banner.
//! - **Each frame** the camera sends: read into RGBA, its statistics (the
//!   face's light, Lumière's correction), made ([`crate::look`], on the
//!   GPU or the CPU), and handed to the source's free buffer, in the format
//!   its readers agreed to, and to the v4l2loopback device labelled
//!   "Hocuspanda" when there is one ([`crate::loopback`]).
//! - **Read** means the source streams or the device has a reader: the
//!   real camera is read while either is. While neither is, the device
//!   gets the still (the dark frame, with the banner). Without the device
//!   (looked for again every ten seconds, from sysfs alone), PipeWire
//!   only.
//!
//! What the streams and the registry say is handled one thing at a time
//! ([`Shared::dispatch`]): a call into PipeWire that says something at
//! once (a stream disconnected tells its state) queues it behind the
//! thing being handled.

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use hocus_link::camera::{
    AwayWhy, Backdrop, CAMERA_DESCRIPTION, CAMERA_INPUT_NODE, CAMERA_NODE, CAMERA_PREFIX,
    CameraLook, FromCamera, PRESENTER_NODE,
};
use pipewire as pw;
use pw::{properties::properties, spa, stream::StreamState};
use spa::pod::Pod;

use crate::{
    away::{self, Card, Watch},
    backdrop::{self, Alpha},
    banner,
    convert::{self, Converter, Input, Output},
    gpu::{Gpu, Wanted},
    look::{self, BYTES, Correction, Cpu, FOLLOW, H, Making, Overlay, W},
    loopback,
    panda::Light,
    pods,
    presenter::{self, Cutout},
    scenes::Scenes,
    segment::{Mask, Segmenter},
    sight::Sight,
};

/// What the compositor asks.
#[derive(Debug)]
pub enum Ask {
    Look(CameraLook),
    /// Its line ended: so does the program.
    Quit,
}

/// How the program runs.
#[derive(Debug, Clone)]
pub struct Options {
    /// PipeWire's socket; else its default.
    pub remote: Option<PathBuf>,
    pub wanted: Wanted,
    /// The name the banner says when the compositor gives none: the
    /// account's.
    pub name: String,
}

/// The face's light follows the frames over about a second: on the
/// clock, not a share of each frame, since a camera in a dim room or a
/// loaded machine gives far fewer than 30 a second, and the screen light
/// would follow several times slower (#1060).
const FACE_FOLLOW: Duration = Duration::from_secs(1);
/// It is said at most this often, when it moved more than [`FACE_STEP`].
const FACE_EVERY: Duration = Duration::from_millis(500);
const FACE_STEP: f32 = 0.004;
/// The dark frame's colour without a camera, the preview's own.
const NO_CAMERA: [u8; 3] = [0x1A, 0x1F, 0x2C];
/// The person looked for every this many frames when only « Je reviens »
/// needs them (three times a second); every frame for Fond and the
/// presenter, every other one while the model takes longer than
/// [`SLOW`].
const AWAY_EVERY: u64 = 10;
/// Every this many frames for the hair's top alone (an accessory on it).
const HAIR_EVERY: u64 = 5;
const SLOW: Duration = Duration::from_millis(20);
/// What « Je reviens » does to the call's picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hidden {
    /// Nothing: the person shows, or no call reads the picture.
    No,
    /// The card stands in for the person until someone is in the
    /// picture again.
    Away,
    /// The card stands in until the screen unlocks, whoever is there.
    Locked,
}

/// The light on the face while the camera is read, and what the
/// compositor was last told of it.
#[derive(Debug, Clone, Copy)]
struct Face {
    light: f32,
    /// The frame it is as of.
    at: Instant,
    told: Option<f32>,
    /// When it was last told, or first measured.
    told_at: Instant,
}

impl Face {
    /// A frame's light, followed over [`FACE_FOLLOW`] whatever the frames'
    /// pace.
    fn follow(&mut self, light: f32, now: Instant) {
        let gap = now.saturating_duration_since(self.at);
        let share = 1.0 - (-gap.as_secs_f32() / FACE_FOLLOW.as_secs_f32()).exp();
        self.light += (light - self.light) * share;
        self.at = now;
    }

    /// The light to tell the compositor now, if any: [`FACE_EVERY`] after
    /// the last time (or the first measure), when it moved.
    fn tell(&mut self, now: Instant) -> Option<f32> {
        let due = now.saturating_duration_since(self.told_at) >= FACE_EVERY;
        let moved = self.told.is_none_or(|t| (t - self.light).abs() > FACE_STEP);
        (due && moved).then(|| {
            self.told = Some(self.light);
            self.told_at = now;
            self.light
        })
    }
}

/// What a frame asks of the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Asked {
    /// Their shape (Fond, the presenter, the panda).
    shaped: bool,
    /// Their hair's top (an accessory on it).
    hair: bool,
    /// Whether they are there (« Je reviens » on).
    away: bool,
}

/// What the person's model makes of a frame it runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Job {
    shaped: bool,
    hair: bool,
}

/// What the person's model does in frame number `frame`: nothing (`None`)
/// unless something needs the person and it is time. Under « Je reviens »'s
/// card only whether someone came back matters, three times a second;
/// while the screen is locked not even that, since only the unlock takes
/// the card away (`owed`: a look missed for it, made at once).
fn person_job(asked: Asked, hidden: Hidden, slow: bool, frame: u64, owed: bool) -> Option<Job> {
    let job = Job {
        shaped: asked.shaped,
        hair: asked.hair,
    };
    let every = match hidden {
        Hidden::Locked => return None,
        Hidden::Away if owed => return Some(job),
        Hidden::Away => AWAY_EVERY,
        Hidden::No if !asked.shaped && !asked.hair && !asked.away => return None,
        Hidden::No => match (asked.shaped, slow) {
            (false, _) if asked.hair => HAIR_EVERY,
            (false, _) => AWAY_EVERY,
            (true, false) => 1,
            (true, true) => 2,
        },
    };
    frame.is_multiple_of(every).then_some(job)
}

/// Without the v4l2loopback device, it is looked for again every this
/// many ticks (ten seconds).
const LOOPBACK_AGAIN: u32 = 20;

#[derive(Debug)]
enum Ev {
    Ask(Ask),
    OutState(StreamState),
    OutFormat(Output),
    InState(StreamState),
    InFormat(Input),
    Node {
        id: u32,
        node: Node,
    },
    Port {
        id: u32,
        port: Port,
    },
    Removed(u32),
    /// Whether the v4l2loopback device has a reader.
    LoopbackRead(bool),
    Tick,
}

#[derive(Debug, Clone)]
struct Node {
    name: String,
    class: String,
    role: String,
    description: String,
    /// A V4L2 device's label, as PipeWire's node of it says it.
    card: String,
}

impl Node {
    /// A real camera: a video source that is not ours nor a screen cast,
    /// nor PipeWire's node of the v4l2loopback device it writes.
    fn camera(&self) -> bool {
        self.class == "Video/Source"
            && !self.name.starts_with(CAMERA_PREFIX)
            && self.role != "Screen"
            && self.card != loopback::LABEL
            && self.description != CAMERA_DESCRIPTION
    }

    /// An infrared one, last.
    fn infrared(&self) -> bool {
        let d = format!(" {} ", self.description.to_lowercase());
        d.contains(" ir ") || d.contains("infrared") || d.contains("infrarouge")
    }
}

#[derive(Debug, Clone, Copy)]
struct Port {
    node: u32,
    output: bool,
}

struct Out {
    stream: pw::stream::StreamRc,
    _listener: pw::stream::StreamListener<()>,
    format: Option<Output>,
}

struct In {
    stream: pw::stream::StreamRc,
    _listener: pw::stream::StreamListener<()>,
    camera: u32,
    /// Read for the presenter alone (its stream named so).
    presenter: bool,
    node: Option<u32>,
    input: Option<Input>,
    link: Option<pw::link::Link>,
}

/// Where the frames are made.
enum Maker {
    Gpu(Box<Gpu>, Cpu),
    Cpu(Cpu),
}

impl Maker {
    fn make(&mut self, frame: &[u8], making: &Making<'_>, out: &mut [u8]) {
        match self {
            Self::Gpu(gpu, cpu) => {
                if !gpu.make(frame, making, out) {
                    tracing::warn!("the GPU failed: this frame made on the CPU");
                    cpu.make(frame, making, out);
                }
            }
            Self::Cpu(cpu) => cpu.make(frame, making, out),
        }
    }

    /// No frame made for a while: the next one is denoised with none.
    fn forget(&mut self) {
        match self {
            Self::Gpu(gpu, cpu) => {
                gpu.forget();
                cpu.forget();
            }
            Self::Cpu(cpu) => cpu.forget(),
        }
    }
}

struct State {
    core: pw::core::CoreRc,
    mainloop: pw::main_loop::MainLoopWeak,
    weak: Weak<Shared>,
    wanted: Wanted,
    name: String,
    tell: Box<dyn Fn(FromCamera)>,
    out: Option<Out>,
    input: Option<In>,
    nodes: BTreeMap<u32, Node>,
    ports: BTreeMap<u32, Port>,
    look: CameraLook,
    overlay: Option<Overlay>,
    maker: Option<Maker>,
    /// The person: the model, its mask kept smooth, the last it said, and
    /// their alpha over the frame.
    segmenter: Option<Segmenter>,
    mask: Mask,
    fresh: Mask,
    alpha: Alpha,
    /// Nobody: the wallpaper whole, under « Je reviens »'s card.
    nobody: Option<Alpha>,
    slow: bool,
    /// The living wallpapers' thread.
    scenes: Scenes,
    /// « Je reviens »: whether the person is there, its card, what was
    /// said of it.
    watch: Watch,
    card: Option<Card>,
    away_told: Option<AwayWhy>,
    /// The person not looked for while the screen was locked: looked for
    /// as soon as it opens.
    look_owed: bool,
    /// The face and the hands (lot 4): their models' threads, Visage,
    /// Cadrage, the gestures and the confetti.
    sight: Sight,
    /// The program's clock, for what moves.
    started: Instant,
    cutout: Box<dyn Fn(Cutout)>,
    correction: Option<Correction>,
    face: Option<Face>,
    frames: u64,
    /// The last frame of the camera's could not be read (said once).
    unread: bool,
    /// Read: the source streams, or the device has a reader.
    read: bool,
    source_read: bool,
    loopback_read: bool,
    /// The v4l2loopback device written, when there is one.
    loopback: Option<loopback::Writer>,
    /// What its thread tells the loop.
    loopback_tell: pw::channel::Sender<bool>,
    /// Its absence (or why it cannot be written) said once.
    loopback_said: bool,
    ticks: u32,
    rgba: Vec<u8>,
    made: Vec<u8>,
    converter: Converter,
}

/// The state and what waits to be handled.
struct Shared {
    state: RefCell<State>,
    pending: RefCell<VecDeque<Ev>>,
}

impl Shared {
    /// `ev` handled, after what waits; or queued, while something is.
    fn dispatch(&self, ev: Ev) {
        self.pending.borrow_mut().push_back(ev);
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return;
        };
        loop {
            let next = self.pending.borrow_mut().pop_front();
            let Some(ev) = next else {
                break;
            };
            state.handle(ev);
        }
    }
}

/// Runs the source until the compositor's line ends.
pub fn run(
    options: Options,
    asks: pw::channel::Receiver<Ask>,
    tell: Box<dyn Fn(FromCamera)>,
    cutout: Box<dyn Fn(Cutout)>,
) -> Result<(), pw::Error> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let props = options.remote.map(|r| {
        properties! {
            *pw::keys::REMOTE_NAME => r.to_string_lossy().into_owned(),
        }
    });
    let core = context.connect_rc(props)?;
    let registry = core.get_registry_rc()?;
    let (loopback_tell, loopback_heard) = pw::channel::channel::<bool>();
    let shared = Rc::new_cyclic(|weak: &Weak<Shared>| Shared {
        state: RefCell::new(State {
            core: core.clone(),
            mainloop: mainloop.downgrade(),
            weak: weak.clone(),
            wanted: options.wanted,
            name: options.name,
            tell,
            out: None,
            input: None,
            nodes: BTreeMap::new(),
            ports: BTreeMap::new(),
            look: CameraLook::default(),
            overlay: None,
            maker: None,
            segmenter: None,
            mask: Mask::default(),
            fresh: Mask::default(),
            alpha: Alpha::default(),
            nobody: None,
            slow: false,
            scenes: Scenes::start(true),
            watch: Watch::default(),
            card: None,
            away_told: None,
            look_owed: false,
            sight: Sight::default(),
            started: Instant::now(),
            cutout,
            correction: None,
            face: None,
            frames: 0,
            unread: false,
            read: false,
            source_read: false,
            loopback_read: false,
            loopback: None,
            loopback_tell,
            loopback_said: false,
            ticks: 0,
            rgba: vec![0; BYTES],
            made: vec![0; BYTES],
            converter: Converter::default(),
        }),
        pending: RefCell::new(VecDeque::new()),
    });
    let on_global = Rc::downgrade(&shared);
    let on_remove = Rc::downgrade(&shared);
    let _registry = registry
        .add_listener_local()
        .global(move |global| {
            let Some(shared) = on_global.upgrade() else {
                return;
            };
            let Some(props) = global.props else {
                return;
            };
            let get = |key: &str| props.get(key).unwrap_or_default().to_owned();
            match global.type_ {
                pw::types::ObjectType::Node => shared.dispatch(Ev::Node {
                    id: global.id,
                    node: Node {
                        name: get("node.name"),
                        class: get("media.class"),
                        role: get("media.role"),
                        description: get("node.description"),
                        card: get("api.v4l2.cap.card"),
                    },
                }),
                pw::types::ObjectType::Port => {
                    let Some(node) = props.get("node.id").and_then(|n| n.parse().ok()) else {
                        return;
                    };
                    shared.dispatch(Ev::Port {
                        id: global.id,
                        port: Port {
                            node,
                            output: props.get("port.direction") == Some("out"),
                        },
                    });
                }
                _ => {}
            }
        })
        .global_remove(move |id| {
            if let Some(shared) = on_remove.upgrade() {
                shared.dispatch(Ev::Removed(id));
            }
        })
        .register();
    let on_ask = Rc::downgrade(&shared);
    let _asks = asks.attach(mainloop.loop_(), move |ask| {
        if let Some(shared) = on_ask.upgrade() {
            shared.dispatch(Ev::Ask(ask));
        }
    });
    let on_loopback = Rc::downgrade(&shared);
    let _loopback = loopback_heard.attach(mainloop.loop_(), move |read| {
        if let Some(shared) = on_loopback.upgrade() {
            shared.dispatch(Ev::LoopbackRead(read));
        }
    });
    let on_tick = Rc::downgrade(&shared);
    let timer = mainloop.loop_().add_timer(move |_| {
        if let Some(shared) = on_tick.upgrade() {
            shared.dispatch(Ev::Tick);
        }
    });
    let half = Duration::from_millis(500);
    let _ = timer.update_timer(Some(half), Some(half));
    shared.state.borrow_mut().publish()?;
    shared.state.borrow_mut().open_loopback();
    mainloop.run();
    // The streams end before the loop and the core they were made on.
    if let Ok(mut state) = shared.state.try_borrow_mut() {
        state.stop_reading();
        state.out = None;
        state.loopback = None;
    }
    Ok(())
}

impl State {
    fn tell(&self, said: FromCamera) {
        (self.tell)(said);
    }

    fn dispatcher(&self) -> impl Fn(Ev) + 'static {
        let weak = self.weak.clone();
        move |ev| {
            if let Some(shared) = weak.upgrade() {
                shared.dispatch(ev);
            }
        }
    }

    /// The source on the graph.
    fn publish(&mut self) -> Result<(), pw::Error> {
        let stream = pw::stream::StreamRc::new(
            self.core.clone(),
            CAMERA_DESCRIPTION,
            properties! {
                *pw::keys::MEDIA_CLASS => "Video/Source",
                *pw::keys::MEDIA_ROLE => "Camera",
                *pw::keys::NODE_NAME => CAMERA_NODE,
                *pw::keys::NODE_DESCRIPTION => CAMERA_DESCRIPTION,
                *pw::keys::APP_NAME => "Hocuspanda",
            },
        )?;
        let states = self.dispatcher();
        let formats = self.dispatcher();
        let listener = stream
            .add_local_listener::<()>()
            .state_changed(move |_, _, old, new| {
                tracing::debug!(?old, ?new, "the source");
                states(Ev::OutState(new));
            })
            .param_changed(move |stream, _, id, param| {
                let Some(param) = param else {
                    return;
                };
                if id != spa::param::ParamType::Format.as_raw() {
                    return;
                }
                let Some(output) = pods::output_of(param) else {
                    return;
                };
                let (stride, size) = output.layout();
                let pod = pods::buffers(stride, size);
                if let Some(pod) = Pod::from_bytes(&pod) {
                    let mut params = [pod];
                    if let Err(err) = stream.update_params(&mut params) {
                        tracing::warn!(%err, "the source's buffers not asked");
                    }
                }
                tracing::info!(?output, "a reader of the source agreed");
                formats(Ev::OutFormat(output));
            })
            .register()?;
        let pod = pods::source_format();
        let pod = Pod::from_bytes(&pod).ok_or(pw::Error::CreationFailed)?;
        stream.connect(
            spa::utils::Direction::Output,
            None,
            pw::stream::StreamFlags::DRIVER | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut [pod],
        )?;
        self.out = Some(Out {
            stream,
            _listener: listener,
            format: None,
        });
        Ok(())
    }

    fn handle(&mut self, ev: Ev) {
        match ev {
            Ev::Ask(Ask::Look(mut look)) => {
                if let Some(banner) = &mut look.banner
                    && banner.name.is_empty()
                {
                    banner.name.clone_from(&self.name);
                }
                if look.banner != self.look.banner {
                    self.overlay = look.banner.as_ref().map(banner::overlay);
                }
                tracing::info!(
                    lighting = look.lighting,
                    banner = look.banner.is_some(),
                    backdrop = ?look.backdrop,
                    away = look.away.is_some(),
                    locked = look.locked,
                    presenter = look.presenter,
                    face = ?look.face,
                    framing = look.framing,
                    gestures = look.gestures,
                    celebrations = look.celebrations,
                    "the camera's look"
                );
                self.sight.told(&look, self.read, Instant::now());
                let changed = look.banner != self.look.banner;
                self.look = look;
                if changed && !self.read {
                    self.still();
                }
                self.camera_wanted();
            }
            Ev::Ask(Ask::Quit) => {
                if let Some(mainloop) = self.mainloop.upgrade() {
                    mainloop.quit();
                }
            }
            Ev::OutState(new) => {
                self.source_read = match new {
                    StreamState::Paused => {
                        if let Some(out) = &self.out {
                            self.tell(FromCamera::Ready {
                                node: out.stream.node_id(),
                            });
                        }
                        false
                    }
                    StreamState::Streaming => true,
                    StreamState::Error(why) => {
                        tracing::warn!(why, "the source failed");
                        false
                    }
                    _ => false,
                };
                self.reading();
            }
            Ev::LoopbackRead(read) => {
                self.loopback_read = read;
                self.reading();
            }
            Ev::OutFormat(output) => {
                if let Some(out) = &mut self.out {
                    out.format = Some(output);
                }
            }
            Ev::InState(new) => {
                let node = self.input.as_ref().map(|i| i.stream.node_id());
                if let (StreamState::Paused | StreamState::Streaming, Some(input)) =
                    (&new, &mut self.input)
                {
                    input.node = node;
                }
                if let StreamState::Error(why) = &new {
                    tracing::warn!(why, "the camera's stream failed");
                }
                self.link();
            }
            Ev::InFormat(input) => {
                tracing::info!(?input, "the camera agreed");
                if let Some(i) = &mut self.input {
                    i.input = Some(input);
                }
            }
            Ev::Node { id, node } => {
                let camera = node.camera();
                self.nodes.insert(id, node);
                if camera && self.wanted() && self.input.is_none() {
                    self.start_reading();
                }
            }
            Ev::Port { id, port } => {
                self.ports.insert(id, port);
                self.link();
            }
            Ev::Removed(id) => {
                self.nodes.remove(&id);
                self.ports.remove(&id);
                if self.input.as_ref().is_some_and(|i| i.camera == id) {
                    tracing::info!(id, "the camera went");
                    self.stop_input();
                    if self.wanted() {
                        self.start_reading();
                    }
                }
            }
            Ev::Tick => {
                if self.read && self.input.is_none() {
                    self.no_camera_frame();
                }
                self.ticks = self.ticks.wrapping_add(1);
                if self.loopback.is_none() && self.ticks.is_multiple_of(LOOPBACK_AGAIN) {
                    self.open_loopback();
                }
            }
        }
    }

    /// Read or not, as the source streams or the device has a reader.
    fn reading(&mut self) {
        let read = self.source_read || self.loopback_read;
        if read == self.read {
            return;
        }
        self.read = read;
        tracing::info!(
            read,
            source = self.source_read,
            v4l2 = self.loopback_read,
            "the source"
        );
        self.tell(FromCamera::Read(read));
        self.camera_wanted();
    }

    /// Whether the real camera is wanted: an application reads the
    /// source, or the presenter is on (the shared screen's stream needs
    /// the person, whether the call shows the camera or not).
    fn wanted(&self) -> bool {
        self.read || self.look.presenter
    }

    /// The real camera read while it is wanted, let go when it is not;
    /// its stream made again when what it reads for changed (an
    /// application, or the presenter alone).
    fn camera_wanted(&mut self) {
        if self.wanted()
            && let Some(input) = &self.input
            && input.presenter == self.read
        {
            self.stop_input();
        }
        let reading = self.maker.is_some();
        if self.wanted() && (!reading || self.input.is_none()) {
            self.start_reading();
        } else if !self.wanted() && reading {
            self.stop_reading();
            self.still();
        }
    }

    /// The v4l2loopback device, if there is one now: written from now on.
    fn open_loopback(&mut self) {
        let tell = self.loopback_tell.clone();
        match loopback::start(move |read| {
            let _ = tell.send(read);
        }) {
            Ok(Some(writer)) => {
                self.loopback = Some(writer);
                self.loopback_said = false;
                if !self.read {
                    self.still();
                }
            }
            Ok(None) => {
                if !self.loopback_said {
                    tracing::info!(
                        "no v4l2loopback device labelled Hocuspanda: the camera is on PipeWire only"
                    );
                    self.loopback_said = true;
                }
            }
            Err(err) => {
                if !self.loopback_said {
                    tracing::warn!(%err, "the v4l2loopback device cannot be written: the camera is on PipeWire only");
                    self.loopback_said = true;
                }
            }
        }
    }

    /// Nothing reads: the device's still, the dark frame with the banner.
    fn still(&mut self) {
        if self.loopback.is_some() {
            self.no_camera_frame();
        }
    }

    /// The camera to read: not an infrared one when another is there,
    /// else the first.
    fn choose(&self) -> Option<u32> {
        let cameras = || self.nodes.iter().filter(|(_, n)| n.camera());
        cameras()
            .find(|(_, n)| !n.infrared())
            .or_else(|| cameras().next())
            .map(|(id, _)| *id)
    }

    fn start_reading(&mut self) {
        if self.maker.is_none() {
            let maker = match Gpu::new(self.wanted) {
                Some(gpu) => {
                    self.tell(FromCamera::Device(Some(gpu.name().to_owned())));
                    Maker::Gpu(Box::new(gpu), Cpu::default())
                }
                None => {
                    self.tell(FromCamera::Device(None));
                    Maker::Cpu(Cpu::default())
                }
            };
            self.maker = Some(maker);
        }
        if self.input.is_some() {
            return;
        }
        let Some(camera) = self.choose() else {
            tracing::info!("no camera to read");
            self.tell(FromCamera::Source(None));
            self.no_camera_frame();
            return;
        };
        let description = self
            .nodes
            .get(&camera)
            .map(|n| n.description.clone())
            .unwrap_or_default();
        match self.read_camera(camera) {
            Ok(input) => {
                tracing::info!(camera, description, "the camera is read");
                self.tell(FromCamera::Source(Some(description)));
                self.input = Some(input);
            }
            Err(err) => tracing::warn!(%err, camera, "the camera cannot be read"),
        }
    }

    fn read_camera(&self, camera: u32) -> Result<In, pw::Error> {
        // For the presenter alone, its stream says so: the in-use sign
        // shows the camera on, for the presenter.
        let presenter = !self.read;
        let (node, app) = if presenter {
            let lang =
                hocus_words::Lang::of_code(&self.look.lang).unwrap_or(hocus_words::Lang::English);
            (
                PRESENTER_NODE,
                hocus_words::shell::camera::PRESENTER.get(lang),
            )
        } else {
            (CAMERA_INPUT_NODE, "Hocuspanda")
        };
        let stream = pw::stream::StreamRc::new(
            self.core.clone(),
            node,
            properties! {
                *pw::keys::MEDIA_TYPE => "Video",
                *pw::keys::MEDIA_CATEGORY => "Capture",
                *pw::keys::MEDIA_ROLE => "Camera",
                *pw::keys::NODE_NAME => node,
                *pw::keys::APP_NAME => app,
                "node.autoconnect" => "false",
            },
        )?;
        let states = self.dispatcher();
        let formats = self.dispatcher();
        let weak = self.weak.clone();
        let listener = stream
            .add_local_listener::<()>()
            .state_changed(move |_, _, old, new| {
                tracing::debug!(?old, ?new, "the camera's stream");
                states(Ev::InState(new));
            })
            .param_changed(move |stream, _, id, param| {
                if id != spa::param::ParamType::Format.as_raw() {
                    return;
                }
                if let Some(input) = param.and_then(pods::input_of) {
                    let pod = pods::camera_buffers();
                    if let Some(pod) = Pod::from_bytes(&pod)
                        && let Err(err) = stream.update_params(&mut [pod])
                    {
                        tracing::warn!(%err, "the camera's buffers not asked");
                    }
                    formats(Ev::InFormat(input));
                }
            })
            .process(move |stream, _| {
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                let Ok(mut state) = shared.state.try_borrow_mut() else {
                    // Something is being handled: this frame is dropped.
                    let _ = stream.dequeue_buffer();
                    return;
                };
                state.frame(stream);
            })
            .register()?;
        let params = pods::camera_formats();
        let mut pods: Vec<&Pod> = params.iter().filter_map(|b| Pod::from_bytes(b)).collect();
        stream.connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::MAP_BUFFERS,
            &mut pods,
        )?;
        Ok(In {
            stream,
            _listener: listener,
            camera,
            presenter,
            node: None,
            input: None,
            link: None,
        })
    }

    /// The camera's output port linked to the stream's input port, once
    /// both are on the graph.
    fn link(&mut self) {
        let Some(input) = &mut self.input else {
            return;
        };
        if input.link.is_some() {
            return;
        }
        let Some(node) = input.node.filter(|n| *n != 0 && *n != u32::MAX) else {
            return;
        };
        let find = |of: u32, output: bool| {
            self.ports
                .iter()
                .find(|(_, p)| p.node == of && p.output == output)
                .map(|(id, _)| *id)
        };
        let (Some(from), Some(to)) = (find(input.camera, true), find(node, false)) else {
            return;
        };
        match self.core.create_object::<pw::link::Link>(
            "link-factory",
            &properties! {
                *pw::keys::LINK_OUTPUT_NODE => input.camera.to_string(),
                *pw::keys::LINK_OUTPUT_PORT => from.to_string(),
                *pw::keys::LINK_INPUT_NODE => node.to_string(),
                *pw::keys::LINK_INPUT_PORT => to.to_string(),
            },
        ) {
            Ok(link) => {
                tracing::debug!(camera = input.camera, node, "linked to the camera");
                input.link = Some(link);
            }
            Err(err) => tracing::warn!(%err, "the camera could not be linked"),
        }
    }

    fn stop_input(&mut self) {
        if let Some(input) = self.input.take() {
            drop(input.link);
            let _ = input.stream.disconnect();
            tracing::info!(camera = input.camera, "the camera is no longer read");
        }
    }

    /// Nothing reads: the camera and the GPU let go.
    fn stop_reading(&mut self) {
        self.stop_input();
        self.maker = None;
        self.correction = None;
        self.face = None;
        self.scenes.want(None);
        self.watch.reset();
        self.mask = Mask::default();
        self.card = None;
        self.sight.reset();
        if self.away_told.take().is_some() {
            self.tell(FromCamera::Away(None));
        }
    }

    /// A frame from the camera's stream, made and handed to the source.
    fn frame(&mut self, stream: &pw::stream::Stream) {
        let Some(input) = self.input.as_ref().and_then(|i| i.input) else {
            let _ = stream.dequeue_buffer();
            return;
        };
        let hidden = self.hidden();
        let job = self.person_job(hidden);
        // Under « Je reviens »'s card the camera's frame is decoded only
        // when the person is looked for in it.
        let decode = hidden == Hidden::No || job.is_some();
        let read = 'read: {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            if !decode {
                break 'read Ok(());
            }
            let Some(data) = buffer.datas_mut().first_mut() else {
                break 'read Err("a buffer without data");
            };
            let (offset, size, stride) = {
                let chunk = data.chunk();
                (
                    chunk.offset() as usize,
                    chunk.size() as usize,
                    u32::try_from(chunk.stride()).unwrap_or(0),
                )
            };
            let kind = data.type_();
            let Some(bytes) = data.data() else {
                tracing::debug!(?kind, "a frame not mapped");
                break 'read Err("a frame not in this process's memory");
            };
            let end = if size == 0 {
                bytes.len()
            } else {
                (offset + size).min(bytes.len())
            };
            let Some(bytes) = bytes.get(offset.min(end)..end) else {
                break 'read Err("a frame's chunk outside its buffer");
            };
            let input = Input { stride, ..input };
            if self.converter.to_rgba(&input, bytes, &mut self.rgba) {
                Ok(())
            } else {
                Err("a frame that cannot be decoded")
            }
        };
        if let Err(why) = read {
            if !self.unread {
                tracing::warn!(
                    ?input,
                    why,
                    "the camera's frames cannot be read: the still is sent"
                );
                self.unread = true;
            }
            return;
        }
        self.unread = false;
        self.frames += 1;
        let now = Instant::now();
        if decode {
            self.light(now);
        }
        let cover = job.and_then(|job| self.look_for_the_person(job));
        let away = match &self.look.away {
            Some(_) => self.watch.update(cover, self.look.locked, now),
            None => {
                self.watch.reset();
                None
            }
        };
        self.tell_away(away.map(|(why, _)| why));
        // The face and the hands looked at while an effect needs them, in
        // a call's picture that shows the person.
        let seen = self.read && away.is_none();
        if seen {
            self.sight.see(&self.look, &self.rgba, now);
        } else {
            self.sight.reset();
        }
        // The plain frame (the banner drawn with it) when nothing of lots
        // 3 and 4 changes it.
        let plain = away.is_none()
            && self.look.backdrop == Backdrop::Room
            && !(seen && self.sight.draws(&self.look));
        if let (Some(maker), Some(correction)) = (&mut self.maker, self.correction) {
            if self.read && away.is_some() {
                // The card stands in for the whole picture: the camera's
                // frame is not made, and the denoise starts afresh after.
                maker.forget();
            } else {
                let making = Making {
                    lighting: self.look.lighting,
                    correction,
                    overlay: if plain { self.overlay.as_ref() } else { None },
                };
                maker.make(&self.rgba, &making, &mut self.made);
            }
        }
        let scene = match (&away, &self.look.away, self.look.backdrop) {
            _ if !self.read => None,
            (Some(_), Some(a), _) => Some(a.scene),
            (None, _, Backdrop::Scene(scene)) => Some(scene),
            _ => None,
        };
        self.scenes.want(scene);
        if !self.read {
            // Read for the presenter alone: its cut-out, nothing else.
            if self.look.presenter
                && let Some(cut) = presenter::cut(&self.made, &self.alpha)
            {
                (self.cutout)(cut);
            }
            return;
        }
        if let Some((_, since)) = away {
            self.away_picture(now.duration_since(since), now);
        } else {
            if self.look.presenter
                && let Some(cut) = presenter::cut(&self.made, &self.alpha)
            {
                (self.cutout)(cut);
            }
            if self.panda() {
                // The panda in the person's place: Fond's wallpaper, else
                // the room without them, blurred; lit as it is.
                let nobody = self.nobody.get_or_insert_with(Alpha::default);
                let light = match self.look.backdrop {
                    Backdrop::Scene(scene) => match self.scenes.latest(scene) {
                        Some(picture) => {
                            backdrop::scene(&mut self.made, nobody, &picture);
                            Light::aurora()
                        }
                        None => {
                            backdrop::emptied(&mut self.made, &self.alpha);
                            Light::room()
                        }
                    },
                    Backdrop::Room | Backdrop::Blur => {
                        backdrop::emptied(&mut self.made, &self.alpha);
                        Light::room()
                    }
                };
                self.sight.panda(&mut self.made, &self.look, &light, now);
            } else {
                match self.look.backdrop {
                    Backdrop::Room => {}
                    Backdrop::Blur => backdrop::blur(&mut self.made, &self.alpha),
                    Backdrop::Scene(scene) => match self.scenes.latest(scene) {
                        Some(picture) => backdrop::scene(&mut self.made, &self.alpha, &picture),
                        // Until its first picture comes, the room blurred.
                        None => backdrop::blur(&mut self.made, &self.alpha),
                    },
                }
            }
            self.sight.on_person(&mut self.made, &self.look, now);
            self.sight.over(&mut self.made, &self.look, now);
        }
        if !plain && let Some(overlay) = &self.overlay {
            look::blend(overlay, &mut self.made);
        }
        self.send();
    }

    /// Whether the panda takes the person's place.
    fn panda(&self) -> bool {
        self.look.face == Some(hocus_link::camera::Wear::Panda)
    }

    /// The light on the decoded frame: the face's, told the compositor
    /// now and then, and Lumière's correction following it.
    fn light(&mut self, now: Instant) {
        let stats = look::stats(&self.rgba, W, H);
        if self.frames == 1 {
            tracing::debug!(?stats, "the camera's first frame");
        }
        let face = self.face.get_or_insert(Face {
            light: stats.face,
            at: now,
            told: None,
            told_at: now,
        });
        face.follow(stats.face, now);
        if let Some(light) = face.tell(now) {
            self.tell(FromCamera::Face(light));
        }
        let wanted = Correction::of(&stats);
        self.correction = Some(
            self.correction
                .map_or(wanted, |c| c.towards(wanted, FOLLOW)),
        );
    }

    /// What « Je reviens » does to the call's picture, as the last frame
    /// left it.
    fn hidden(&self) -> Hidden {
        if !self.read || self.look.away.is_none() || self.away_told.is_none() {
            Hidden::No
        } else if self.look.locked {
            Hidden::Locked
        } else {
            Hidden::Away
        }
    }

    /// What the person's model does in the next frame; a look missed for
    /// the lock is made up for as soon as it opens.
    fn person_job(&mut self, hidden: Hidden) -> Option<Job> {
        let asked = Asked {
            // The panda takes the person's place: what is behind them,
            // without them.
            shaped: self.look.backdrop != Backdrop::Room || self.look.presenter || self.panda(),
            hair: self.read && Sight::wants_hair(&self.look),
            away: self.look.away.is_some(),
        };
        let job = person_job(asked, hidden, self.slow, self.frames + 1, self.look_owed);
        self.look_owed = match hidden {
            Hidden::Locked => true,
            Hidden::No | Hidden::Away => self.look_owed && job.is_none(),
        };
        job
    }

    /// The person looked for in this frame, as `job` asks: their share of
    /// the picture. Their mask follows what the model said, and their
    /// alpha over the frame with it.
    fn look_for_the_person(&mut self, job: Job) -> Option<f32> {
        let Job { shaped, hair } = job;
        if self.segmenter.is_none() {
            match Segmenter::new() {
                Ok(model) => self.segmenter = Some(model),
                Err(err) => {
                    tracing::warn!(%err, "the person's model does not load");
                    self.look.backdrop = Backdrop::Room;
                    self.look.presenter = false;
                    self.look.away = None;
                    return None;
                }
            }
        }
        let segmenter = self.segmenter.as_mut()?;
        let started = Instant::now();
        if let Err(err) = segmenter.run(&self.rgba, W, H, [0, 1, 2], &mut self.fresh) {
            tracing::warn!(%err, "the person's model failed");
            return None;
        }
        let took = started.elapsed();
        if (took > SLOW) != self.slow {
            self.slow = took > SLOW;
            tracing::info!(?took, "the person's model");
        }
        self.mask.follow(&self.fresh);
        if shaped {
            self.alpha.from_mask(&self.mask);
        }
        if hair {
            self.sight.hair(&self.mask);
        }
        Some(self.fresh.cover())
    }

    fn tell_away(&mut self, why: Option<AwayWhy>) {
        if why != self.away_told {
            tracing::info!(?why, "« Je reviens »");
            self.away_told = why;
            self.tell(FromCamera::Away(why));
            if why.is_none() {
                self.card = None;
            }
        }
    }

    /// « Je reviens »: the living wallpaper (or the board's night until
    /// it comes), its card over it, the person away for `away`.
    fn away_picture(&mut self, away: Duration, now: Instant) {
        let t = now.duration_since(self.started).as_secs_f32();
        let scene = self.look.away.as_ref().map(|a| a.scene);
        let picture = scene.and_then(|s| self.scenes.latest(s));
        match picture {
            Some(picture) => {
                let nobody = self.nobody.get_or_insert_with(Alpha::default);
                backdrop::scene(&mut self.made, nobody, &picture);
            }
            None => away::night(&mut self.made, t),
        }
        let lang = self
            .look
            .away
            .as_ref()
            .and_then(|a| hocus_words::Lang::of_code(&a.lang))
            .unwrap_or(hocus_words::Lang::English);
        let said = (
            hocus_words::camera::BACK_IN_A_MOMENT.get(lang).to_owned(),
            away::since_words(lang, away),
        );
        if self.card.as_ref().is_none_or(|c| c.said != said) {
            self.card = Some(Card::draw(&said.0, &said.1));
        }
        if let Some(card) = &self.card {
            card.over(&mut self.made, t);
        }
    }

    /// Without a camera, a dark frame, with the banner.
    fn no_camera_frame(&mut self) {
        for px in self.rgba.as_chunks_mut::<4>().0.iter_mut() {
            let [r, g, b] = NO_CAMERA;
            px.copy_from_slice(&[r, g, b, 255]);
        }
        let making = Making {
            lighting: false,
            correction: Correction::NONE,
            overlay: self.overlay.as_ref(),
        };
        Cpu::default().make(&self.rgba, &making, &mut self.made);
        self.send();
    }

    /// The made frame to the v4l2loopback device, and into the source's
    /// free buffer, if a reader is ready.
    fn send(&mut self) {
        if let Some(loopback) = &self.loopback {
            loopback.send(&self.made);
        }
        let Some(out) = &self.out else {
            return;
        };
        if out.stream.state() != StreamState::Streaming {
            return;
        }
        let format = out.format.unwrap_or(Output::Bgrx);
        let Some(mut buffer) = out.stream.dequeue_buffer() else {
            tracing::debug!("no free buffer: a frame dropped");
            return;
        };
        if let Some(data) = buffer.datas_mut().first_mut() {
            let written = data
                .data()
                .map_or(0, |memory| convert::write(&self.made, format, memory));
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = i32::try_from(format.layout().0).unwrap_or(i32::MAX);
            *chunk.size_mut() = u32::try_from(written).unwrap_or(0);
        }
        drop(buffer);
        if out.stream.is_driving() {
            let _ = out.stream.trigger_process();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frames the person's model runs on out of the next `n`, and
    /// what it makes of them.
    fn runs(asked: Asked, hidden: Hidden, n: u64) -> Vec<Job> {
        (1..=n)
            .filter_map(|frame| person_job(asked, hidden, false, frame, false))
            .collect()
    }

    const FOND: Asked = Asked {
        shaped: true,
        hair: false,
        away: true,
    };

    /// Fond needs the person every frame; under « Je reviens »'s card only
    /// whether someone came back, three times a second (#987).
    #[test]
    fn under_the_card_the_person_is_looked_for_three_times_a_second() {
        assert_eq!(runs(FOND, Hidden::No, 30).len(), 30);
        let away = runs(FOND, Hidden::Away, 30);
        assert_eq!(away.len(), 3, "{away:?}");
    }

    /// Locked during a call the card stays whoever is there: the person's
    /// model does not run at all, and looks at once as the screen opens.
    #[test]
    fn while_locked_the_person_s_model_does_not_run() {
        for asked in [
            FOND,
            Asked {
                shaped: false,
                hair: false,
                away: true,
            },
            Asked {
                shaped: true,
                hair: true,
                away: true,
            },
        ] {
            assert_eq!(runs(asked, Hidden::Locked, 300), [], "{asked:?}");
        }
        // The frame after the unlock, whatever its number.
        assert_eq!(
            person_job(FOND, Hidden::Away, false, 7, true),
            Some(Job {
                shaped: true,
                hair: false,
            })
        );
    }

    /// Nothing needs the person: the model never runs.
    #[test]
    fn nothing_asked_nothing_run() {
        let nothing = Asked {
            shaped: false,
            hair: false,
            away: false,
        };
        assert_eq!(runs(nothing, Hidden::No, 300), []);
    }

    /// The face's light after a second of frames at `fps`, from dark to
    /// bright, and how many times it was told.
    fn a_second_at(fps: u32) -> (f32, usize) {
        let start = Instant::now();
        let mut face = Face {
            light: 0.1,
            at: start,
            told: None,
            told_at: start,
        };
        let mut told = 0;
        for frame in 1..=fps {
            let now = start + Duration::from_secs(1) * frame / fps;
            face.follow(0.8, now);
            told += usize::from(face.tell(now).is_some());
        }
        (face.light, told)
    }

    /// A camera giving 30 frames a second or 3 (a dim room, a loaded
    /// machine): the light follows as fast, and is told at most every
    /// half second, on the first frame after (#1060).
    #[test]
    fn the_face_follows_on_the_clock_whatever_the_frames_pace() {
        let (fast, fast_told) = a_second_at(30);
        let (slow, slow_told) = a_second_at(3);
        assert!((fast - slow).abs() < 0.01, "{fast} at 30 fps, {slow} at 3");
        assert!((0.5..0.6).contains(&fast), "{fast}");
        assert_eq!((fast_told, slow_told), (2, 1));
    }
}
