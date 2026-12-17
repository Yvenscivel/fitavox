//! GStreamer recording engine: builds the pipeline for a recording, and
//! handles start, pause, resume and a clean stop (EOS, so the file is valid).

use crate::i18n::tr;
use std::{
    cell::{Cell, RefCell},
    os::fd::{AsRawFd, OwnedFd},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use gst::prelude::*;
use gtk::glib;

use crate::config::{AreaFraction, AudioFormat, VideoFormat};

/// Where the picture comes from.
pub enum VideoSource {
    /// A screencast stream handed over by the desktop portal.
    PipeWire {
        /// Portal connection; `None` uses the default PipeWire daemon.
        fd: Option<OwnedFd>,
        node_id: u32,
        /// Part of the stream to keep (area mode). `None` keeps everything.
        crop: Option<AreaFraction>,
    },
    /// A moving test picture, used by the self test.
    Test { crop: Option<AreaFraction> },
}

pub enum Output {
    Video(VideoFormat),
    Audio(AudioFormat),
}

pub struct RecordSpec {
    pub video: Option<VideoSource>,
    pub system_audio: bool,
    pub microphone: bool,
    pub framerate: u32,
    /// Largest height of the video; bigger sources are scaled down.
    pub max_height: i32,
    pub output: Output,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecState {
    Idle,
    Recording,
    Paused,
    Stopping,
    Done,
}

pub enum RecEvent {
    Finished(PathBuf),
    Failed(String),
}

type EventHandler = Box<dyn Fn(RecEvent)>;

struct Inner {
    pipeline: gst::Pipeline,
    path: PathBuf,
    state: Cell<RecState>,
    started: Cell<Option<Instant>>,
    accumulated: Cell<Duration>,
    level: Arc<AtomicU32>,
    sys_volume: gst::Element,
    mic_volume: gst::Element,
    handler: RefCell<Option<EventHandler>>,
    bus_watch: RefCell<Option<gst::bus::BusWatchGuard>>,
    stop_timeout: RefCell<Option<glib::SourceId>>,
    // Keeps the PipeWire fd open for as long as the pipeline lives.
    _fd: Option<OwnedFd>,
}

#[derive(Clone)]
pub struct Recorder(Rc<Inner>);

impl Recorder {
    pub fn new(spec: RecordSpec) -> Result<Self> {
        if spec.video.is_none() && !spec.system_audio && !spec.microphone {
            bail!(tr("Nada para gravar: ligue o som do computador ou o microfone."));
        }
        if let Some(dir) = spec.path.parent() {
            std::fs::create_dir_all(dir).context(tr("Não foi possível criar a pasta de destino"))?;
        }

        let pipeline = gst::Pipeline::with_name("fitavox");
        // One clock for screen and audio so they stay in sync.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));

        let level = Arc::new(AtomicU32::new(0));
        let (audio_tail, sys_volume, mic_volume) =
            build_audio(&pipeline, spec.system_audio, spec.microphone, &level)?;
        let audio_tail = Some(audio_tail);

        let sink = make("filesink")?;
        sink.set_property("location", spec.path.to_string_lossy().to_string());
        pipeline.add(&sink)?;

        let mut fd_keep = None;

        match spec.output {
            Output::Audio(format) => {
                let tail = audio_tail.ok_or_else(|| anyhow!("Gravação só de áudio sem fonte de áudio"))?;
                let enc = bin(audio_only_encoder(format))?;
                pipeline.add(&enc)?;
                tail.link(&enc)?;
                enc.link(&sink)?;
            }
            Output::Video(format) => {
                let source = spec.video.ok_or_else(|| anyhow!("Gravação de vídeo sem fonte de vídeo"))?;
                let (video_tail, fd) = build_video(&pipeline, source, spec.framerate, spec.max_height)?;
                fd_keep = fd;

                let venc = bin(&video_encoder(format, spec.framerate))?;
                let mux = make(muxer(format))?;
                pipeline.add_many([&venc, &mux])?;
                video_tail.link(&venc)?;
                venc.link(&mux).context("Falha ao ligar o vídeo no arquivo")?;

                if let Some(tail) = audio_tail {
                    let aenc = bin(&audio_encoder_for_video(format))?;
                    let q = queue()?;
                    pipeline.add_many([&aenc, &q])?;
                    tail.link(&aenc)?;
                    aenc.link(&q)?;
                    q.link(&mux).context("Falha ao ligar o áudio no arquivo")?;
                }
                mux.link(&sink)?;
            }
        }

        Ok(Self(Rc::new(Inner {
            pipeline,
            path: spec.path,
            state: Cell::new(RecState::Idle),
            started: Cell::new(None),
            accumulated: Cell::new(Duration::ZERO),
            level,
            sys_volume,
            mic_volume,
            handler: RefCell::new(None),
            bus_watch: RefCell::new(None),
            stop_timeout: RefCell::new(None),
            _fd: fd_keep,
        })))
    }

    pub fn connect_event(&self, f: impl Fn(RecEvent) + 'static) {
        self.0.handler.replace(Some(Box::new(f)));
    }

    pub fn path(&self) -> &PathBuf {
        &self.0.path
    }

    pub fn state(&self) -> RecState {
        self.0.state.get()
    }

    /// Recorded time, not counting pauses.
    pub fn elapsed(&self) -> Duration {
        let running = self
            .0
            .started
            .get()
            .map(|t| t.elapsed())
            .unwrap_or_default();
        self.0.accumulated.get() + running
    }

    /// Audio peak of the last few milliseconds, from 0.0 to 1.0.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.0.level.load(Ordering::Relaxed))
    }

    /// Turns the computer sound on or off, also while recording.
    pub fn set_system_audio(&self, on: bool) {
        self.0.sys_volume.set_property("mute", !on);
    }

    /// Turns the microphone on or off, also while recording.
    pub fn set_microphone(&self, on: bool) {
        self.0.mic_volume.set_property("mute", !on);
    }

    pub fn start(&self) -> Result<()> {
        let weak = Rc::downgrade(&self.0);
        let bus = self.0.pipeline.bus().context("Pipeline sem bus")?;
        let guard = bus.add_watch_local(move |_, msg| {
            let Some(inner) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let rec = Recorder(inner);
            rec.handle_message(msg);
            glib::ControlFlow::Continue
        })?;
        self.0.bus_watch.replace(Some(guard));

        self.0
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| anyhow!(tr("Não foi possível iniciar a gravação")))?;
        self.0.started.set(Some(Instant::now()));
        self.0.state.set(RecState::Recording);
        Ok(())
    }

    pub fn pause(&self) {
        if self.state() != RecState::Recording {
            return;
        }
        if self.0.pipeline.set_state(gst::State::Paused).is_ok() {
            if let Some(t) = self.0.started.take() {
                self.0.accumulated.set(self.0.accumulated.get() + t.elapsed());
            }
            self.0.state.set(RecState::Paused);
            self.0.level.store(0, Ordering::Relaxed);
        }
    }

    pub fn resume(&self) {
        if self.state() != RecState::Paused {
            return;
        }
        if self.0.pipeline.set_state(gst::State::Playing).is_ok() {
            self.0.started.set(Some(Instant::now()));
            self.0.state.set(RecState::Recording);
        }
    }

    pub fn toggle_pause(&self) {
        match self.state() {
            RecState::Recording => self.pause(),
            RecState::Paused => self.resume(),
            _ => {}
        }
    }

    /// Ends the recording. The file is complete when `Finished` arrives.
    pub fn stop(&self) {
        let state = self.state();
        if !matches!(state, RecState::Recording | RecState::Paused) {
            return;
        }
        if let Some(t) = self.0.started.take() {
            self.0.accumulated.set(self.0.accumulated.get() + t.elapsed());
        }
        self.0.state.set(RecState::Stopping);
        if state == RecState::Paused {
            // EOS only travels through a running pipeline.
            let _ = self.0.pipeline.set_state(gst::State::Playing);
        }
        self.0.pipeline.send_event(gst::event::Eos::new());

        // If EOS never comes back (a source hung), close anyway.
        let weak = Rc::downgrade(&self.0);
        let id = glib::timeout_add_local_once(Duration::from_secs(6), move || {
            if let Some(inner) = weak.upgrade() {
                inner.stop_timeout.replace(None);
                Recorder(inner).finish(None);
            }
        });
        self.0.stop_timeout.replace(Some(id));
    }

    fn handle_message(&self, msg: &gst::Message) {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(_) => self.finish(None),
            MessageView::Error(err) => {
                let text = format!(
                    "{} ({})",
                    err.error(),
                    err.debug().map(|d| d.to_string()).unwrap_or_default()
                );
                eprintln!("Recording error: {text}");
                self.finish(Some(err.error().to_string()));
            }
            _ => {}
        }
    }

    fn finish(&self, error: Option<String>) {
        if self.state() == RecState::Done {
            return;
        }
        if let Some(id) = self.0.stop_timeout.take() {
            id.remove();
        }
        let _ = self.0.pipeline.set_state(gst::State::Null);
        self.0.bus_watch.replace(None);
        self.0.started.set(None);
        self.0.state.set(RecState::Done);
        self.0.level.store(0, Ordering::Relaxed);

        let event = match error {
            Some(e) => RecEvent::Failed(e),
            None => RecEvent::Finished(self.0.path.clone()),
        };
        if let Some(handler) = self.0.handler.borrow().as_ref() {
            handler(event);
        }
    }
}

fn make(factory: &str) -> Result<gst::Element> {
    gst::ElementFactory::make(factory)
        .build()
        .with_context(|| format!("{}: {factory}", tr("Plugin do GStreamer ausente")))
}

fn bin(description: &str) -> Result<gst::Element> {
    let bin = gst::parse::bin_from_description(description, true)
        .with_context(|| format!("Não foi possível montar: {description}"))?;
    Ok(bin.upcast())
}

fn queue() -> Result<gst::Element> {
    let q = make("queue")?;
    q.set_property("max-size-buffers", 0u32);
    q.set_property("max-size-bytes", 0u32);
    q.set_property("max-size-time", 5 * gst::ClockTime::SECOND.nseconds());
    Ok(q)
}

fn caps_filter(caps: &str) -> Result<gst::Element> {
    let f = make("capsfilter")?;
    let caps: gst::Caps = caps.parse().map_err(|_| anyhow!("caps inválidas: {caps}"))?;
    f.set_property("caps", caps);
    Ok(f)
}

/// One microphone or system-sound input, converted to a common format.
/// Returns the last element and the volume element used to mute it live.
fn audio_input(
    pipeline: &gst::Pipeline,
    device: Option<&str>,
    on: bool,
) -> Result<(gst::Element, gst::Element)> {
    let src = make("pulsesrc")?;
    if let Some(device) = device {
        src.set_property("device", device);
    }
    src.set_property("provide-clock", false);
    let convert = make("audioconvert")?;
    let resample = make("audioresample")?;
    let caps = caps_filter("audio/x-raw,format=F32LE,rate=48000,channels=2,layout=interleaved")?;
    let volume = make("volume")?;
    volume.set_property("mute", !on);
    let q = queue()?;
    pipeline.add_many([&src, &convert, &resample, &caps, &volume, &q])?;
    gst::Element::link_many([&src, &convert, &resample, &caps, &volume, &q])?;
    Ok((q, volume))
}

/// System sound and microphone, mixed, with a level probe. Both inputs are
/// always captured; the one switched off is muted, so either can be turned
/// on or off while recording. Returns the element carrying the final raw
/// audio and the two volume elements (system, microphone).
fn build_audio(
    pipeline: &gst::Pipeline,
    system: bool,
    mic: bool,
    level: &Arc<AtomicU32>,
) -> Result<(gst::Element, gst::Element, gst::Element)> {
    // The monitor of the default output: everything the computer plays.
    let (sys_tail, sys_volume) = audio_input(pipeline, Some("@DEFAULT_MONITOR@"), system)?;
    let (mic_tail, mic_volume) = audio_input(pipeline, None, mic)?;
    let mixed = make("audiomixer")?;
    pipeline.add(&mixed)?;
    sys_tail.link(&mixed)?;
    mic_tail.link(&mixed)?;

    let caps = caps_filter("audio/x-raw,format=F32LE,rate=48000,channels=2,layout=interleaved")?;
    let q = queue()?;
    pipeline.add_many([&caps, &q])?;
    gst::Element::link_many([&mixed, &caps, &q])?;

    let level = level.clone();
    let pad = caps.static_pad("src").unwrap();
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(buffer) = info.buffer()
            && let Ok(map) = buffer.map_readable()
        {
            let peak = map
                .as_slice()
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).abs())
                .fold(0.0f32, f32::max)
                .min(1.0);
            level.store(peak.to_bits(), Ordering::Relaxed);
        }
        gst::PadProbeReturn::Ok
    });

    Ok((q, sys_volume, mic_volume))
}

/// The screen picture: source, constant frame rate, optional crop, fixed
/// even size, I420. Returns the last element and the fd to keep open.
fn build_video(
    pipeline: &gst::Pipeline,
    source: VideoSource,
    framerate: u32,
    max_height: i32,
) -> Result<(gst::Element, Option<OwnedFd>)> {
    let is_test = matches!(source, VideoSource::Test { .. });
    let (src, crop, fd) = match source {
        VideoSource::PipeWire { fd, node_id, crop } => {
            let src = make("pipewiresrc")?;
            if let Some(fd) = &fd {
                src.set_property("fd", fd.as_raw_fd());
            }
            src.set_property("path", node_id.to_string());
            src.set_property("do-timestamp", true);
            // GNOME only sends frames when something changes on screen.
            src.set_property("keepalive-time", 1000i32);
            (src, crop, fd)
        }
        VideoSource::Test { crop } => {
            let src = make("videotestsrc")?;
            src.set_property("is-live", true);
            src.set_property_from_str("pattern", "ball");
            (src, crop, None)
        }
    };

    // The test picture imitates a large (2560x1600) screen.
    let sysmem = caps_filter(if is_test {
        "video/x-raw,width=2560,height=1600"
    } else {
        "video/x-raw"
    })?;
    let q1 = queue()?;
    let rate = make("videorate")?;
    rate.set_property("skip-to-first", true);
    let rate_caps = caps_filter(&format!("video/x-raw,framerate={framerate}/1"))?;
    let cropper = make("videocrop")?;
    let scale = make("videoscale")?;
    scale.set_property("add-borders", true);
    let size_caps = make("capsfilter")?;
    let convert = make("videoconvert")?;
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().min(8) as u32)
        .unwrap_or(2);
    convert.set_property("n-threads", threads);
    let format_caps = caps_filter("video/x-raw,format=I420")?;
    let q2 = queue()?;

    let chain = [
        &src, &sysmem, &q1, &rate, &rate_caps, &cropper, &scale, &size_caps, &convert,
        &format_caps, &q2,
    ];
    pipeline.add_many(chain)?;
    gst::Element::link_many(chain)?;

    // When the stream size is known (or changes), crop the chosen area and
    // keep the output size fixed and even, as the encoders require.
    let fixed_size = std::sync::Mutex::new(None::<(i32, i32)>);
    let cropper_weak = cropper.downgrade();
    let size_caps_weak = size_caps.downgrade();
    let pad = cropper.static_pad("sink").unwrap();
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
        let Some(gst::EventView::Caps(ev)) = info.event().map(|e| e.view()) else {
            return gst::PadProbeReturn::Ok;
        };
        let Some(s) = ev.caps().structure(0) else {
            return gst::PadProbeReturn::Ok;
        };
        let (Ok(w), Ok(h)) = (s.get::<i32>("width"), s.get::<i32>("height")) else {
            return gst::PadProbeReturn::Ok;
        };
        let (Some(cropper), Some(size_caps)) = (cropper_weak.upgrade(), size_caps_weak.upgrade())
        else {
            return gst::PadProbeReturn::Ok;
        };

        let area = crop.unwrap_or(AreaFraction { x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
        let left = ((area.x * w as f64).round() as i32).clamp(0, w - 2);
        let top = ((area.y * h as f64).round() as i32).clamp(0, h - 2);
        let mut out_w = ((area.w * w as f64).round() as i32).clamp(2, w - left);
        let mut out_h = ((area.h * h as f64).round() as i32).clamp(2, h - top);
        out_w -= out_w % 2;
        out_h -= out_h % 2;
        cropper.set_property("left", left);
        cropper.set_property("top", top);
        cropper.set_property("right", w - left - out_w);
        cropper.set_property("bottom", h - top - out_h);

        let mut fixed = fixed_size.lock().unwrap();
        if fixed.is_none() {
            // Quality: scale down to the chosen height, keeping the shape.
            let (mut fw, mut fh) = (out_w, out_h);
            if fh > max_height {
                fw = ((fw as f64 * max_height as f64 / fh as f64).round() as i32).max(2);
                fh = max_height;
                fw -= fw % 2;
            }
            *fixed = Some((fw, fh));
            let caps = gst::Caps::builder("video/x-raw")
                .field("width", fw)
                .field("height", fh)
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .build();
            size_caps.set_property("caps", caps);
        }
        gst::PadProbeReturn::Ok
    });

    Ok((q2, fd))
}

fn video_encoder(format: VideoFormat, framerate: u32) -> String {
    let keyint = framerate * 2;
    match format {
        VideoFormat::Mp4 | VideoFormat::Mkv => format!(
            "x264enc speed-preset=superfast tune=zerolatency pass=qual quantizer=21 \
             key-int-max={keyint} threads=0 ! video/x-h264,profile=high ! h264parse"
        ),
        VideoFormat::Webm => {
            let threads = std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(2);
            format!(
                "vp8enc deadline=1 cpu-used=16 threads={threads} end-usage=cq cq-level=10 \
                 target-bitrate=8000000 min-quantizer=4 max-quantizer=48 \
                 keyframe-max-dist={keyint}"
            )
        }
    }
}

fn audio_encoder_for_video(format: VideoFormat) -> String {
    match format {
        VideoFormat::Mp4 => {
            let aac = if gst::ElementFactory::find("avenc_aac").is_some() {
                "avenc_aac bitrate=192000"
            } else {
                "voaacenc bitrate=192000"
            };
            format!("audioconvert ! audioresample ! {aac} ! aacparse")
        }
        VideoFormat::Webm | VideoFormat::Mkv => "audioconvert ! opusenc bitrate=160000".into(),
    }
}

fn muxer(format: VideoFormat) -> &'static str {
    match format {
        VideoFormat::Mp4 => "mp4mux",
        VideoFormat::Webm => "webmmux",
        VideoFormat::Mkv => "matroskamux",
    }
}

fn audio_only_encoder(format: AudioFormat) -> &'static str {
    match format {
        AudioFormat::Mp3 => {
            "audioconvert ! lamemp3enc target=bitrate bitrate=192 cbr=true ! xingmux ! id3v2mux"
        }
        AudioFormat::Opus => "audioconvert ! opusenc bitrate=160000 ! oggmux",
        AudioFormat::Wav => "audioconvert ! audio/x-raw,format=S16LE ! wavenc",
    }
}

/// File name for a new recording, e.g. "Fitavox-2026-12-16-21-04-33.mp4".
pub fn new_file_path(folder: &std::path::Path, extension: &str, audio: bool) -> PathBuf {
    let now = glib::DateTime::now_local()
        .and_then(|d| d.format("%Y-%m-%d-%H-%M-%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "gravacao".into());
    let prefix = if audio { "Fitavox-Audio" } else { "Fitavox" };
    let mut path = folder.join(format!("{prefix}-{now}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{prefix}-{now}-{n}.{extension}"));
        n += 1;
    }
    path
}

/// Where a single still frame comes from.
pub enum FrameSource {
    PipeWire { fd: Option<OwnedFd>, node_id: u32 },
    Test,
}

/// A still RGBA frame.
pub struct Frame {
    pub width: i32,
    pub height: i32,
    pub stride: usize,
    pub data: Vec<u8>,
}

impl Frame {
    pub fn into_texture(self) -> gtk::gdk::Texture {
        let bytes = glib::Bytes::from_owned(self.data);
        gtk::gdk::MemoryTexture::new(
            self.width,
            self.height,
            gtk::gdk::MemoryFormat::R8g8b8a8,
            &bytes,
            self.stride,
        )
        .upcast()
    }
}

/// Takes one frame of the screen (blocking, up to a few seconds), used as
/// the background of the area selector.
pub fn grab_frame(source: FrameSource) -> Result<Frame> {
    let pipeline = gst::Pipeline::new();
    let (src, _fd) = match source {
        FrameSource::PipeWire { fd, node_id } => {
            let src = make("pipewiresrc")?;
            if let Some(fd) = &fd {
                src.set_property("fd", fd.as_raw_fd());
            }
            src.set_property("path", node_id.to_string());
            src.set_property("num-buffers", 1i32);
            (src, Some(fd))
        }
        FrameSource::Test => {
            let src = make("videotestsrc")?;
            src.set_property("num-buffers", 1i32);
            src.set_property_from_str("pattern", "smpte");
            (src, None)
        }
    };
    let sysmem = caps_filter("video/x-raw")?;
    let convert = make("videoconvert")?;
    let rgba = caps_filter("video/x-raw,format=RGBA")?;
    let sink = make("fakesink")?;
    sink.set_property("enable-last-sample", true);
    sink.set_property("sync", false);
    let chain = [&src, &sysmem, &convert, &rgba, &sink];
    pipeline.add_many(chain)?;
    gst::Element::link_many(chain)?;

    pipeline
        .set_state(gst::State::Playing)
        .map_err(|_| anyhow!("não foi possível ler a tela"))?;
    let bus = pipeline.bus().context("sem bus")?;
    let mut failure = None;
    for msg in bus.iter_timed(gst::ClockTime::from_seconds(5)) {
        match msg.view() {
            gst::MessageView::Eos(_) => break,
            gst::MessageView::Error(e) => {
                failure = Some(e.error().to_string());
                break;
            }
            _ => {}
        }
    }
    let sample = sink.property::<Option<gst::Sample>>("last-sample");
    let _ = pipeline.set_state(gst::State::Null);
    if let Some(f) = failure {
        bail!("leitura da tela falhou: {f}");
    }

    let sample = sample.context("nenhum quadro da tela chegou")?;
    let s = sample.caps().and_then(|c| c.structure(0).map(|s| s.to_owned())).context("sem formato")?;
    let width = s.get::<i32>("width")?;
    let height = s.get::<i32>("height")?;
    let buffer = sample.buffer().context("quadro vazio")?;
    let map = buffer.map_readable()?;
    let data = map.as_slice().to_vec();
    let stride = data.len() / height.max(1) as usize;
    Ok(Frame { width, height, stride, data })
}
