//! Command line checks of the recording engine, without the window:
//!
//!   fitavox --selftest-audio OUT SECONDS system|mic|both [--pause]
//!   fitavox --selftest-video OUT SECONDS [--area] [--height H]
//!   fitavox --selftest-grab OUT.png
//!   fitavox --analyze FILE
//!
//! The format comes from the extension of OUT.

use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Result, anyhow, bail};
use gst::prelude::*;
use gtk::glib;

use crate::{
    config::{AreaFraction, AudioFormat, VideoFormat},
    recorder::{Output, RecEvent, RecordSpec, Recorder, VideoSource},
};

pub fn run(args: &[String]) -> Option<i32> {
    let cmd = args.get(1)?.as_str();
    if !matches!(cmd, "--selftest-audio" | "--selftest-video" | "--selftest-grab" | "--analyze") {
        return None;
    }
    gst::init().expect("GStreamer init");
    let result = match cmd {
        "--selftest-audio" => record(args, false),
        "--selftest-video" => record(args, true),
        "--selftest-grab" => grab(args),
        _ => args
            .get(2)
            .ok_or_else(|| anyhow!("faltou o arquivo"))
            .and_then(|f| analyze(f)),
    };
    match result {
        Ok(()) => Some(0),
        Err(err) => {
            eprintln!("FALHOU: {err:#}");
            Some(1)
        }
    }
}

fn record(args: &[String], video: bool) -> Result<()> {
    let path = PathBuf::from(args.get(2).ok_or_else(|| anyhow!("faltou OUT"))?);
    let seconds: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(4);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let pause = args.iter().any(|a| a == "--pause");
    // --node N: a real PipeWire screen stream instead of the test picture.
    let node: Option<u32> = args
        .iter()
        .position(|a| a == "--node")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok());

    let (system, mic) = if video {
        (true, true)
    } else {
        match args.get(4).map(String::as_str) {
            Some("system") => (true, false),
            Some("mic") => (false, true),
            _ => (true, true),
        }
    };

    let output = if video {
        Output::Video(match ext {
            "webm" => VideoFormat::Webm,
            "mkv" => VideoFormat::Mkv,
            _ => VideoFormat::Mp4,
        })
    } else {
        Output::Audio(match ext {
            "ogg" => AudioFormat::Opus,
            "wav" => AudioFormat::Wav,
            _ => AudioFormat::Mp3,
        })
    };
    let crop = args
        .iter()
        .any(|a| a == "--area")
        .then_some(AreaFraction { x: 0.25, y: 0.1, w: 0.5, h: 0.333 });

    let rec = Recorder::new(RecordSpec {
        video: video.then(|| match node {
            Some(node_id) => VideoSource::PipeWire { fd: None, node_id, crop },
            None => VideoSource::Test { crop },
        }),
        system_audio: system,
        microphone: mic,
        framerate: 30,
        max_height: args
            .iter()
            .position(|a| a == "--height")
            .and_then(|i| args.get(i + 1))
            .and_then(|h| h.parse().ok())
            .unwrap_or(1080),
        output,
        path: path.clone(),
    })?;

    let main_loop = glib::MainLoop::new(None, false);
    let failed = Rc::new(Cell::new(None::<String>));
    {
        let main_loop = main_loop.clone();
        let failed = failed.clone();
        rec.connect_event(move |ev| {
            if let RecEvent::Failed(e) = ev {
                failed.replace(Some(e));
            }
            main_loop.quit();
        });
    }
    rec.start()?;

    let max_level = Rc::new(Cell::new(0f32));
    {
        let rec = rec.clone();
        let max_level = max_level.clone();
        glib::timeout_add_local(Duration::from_millis(50), move || {
            max_level.set(max_level.get().max(rec.level()));
            glib::ControlFlow::Continue
        });
    }

    if args.iter().any(|a| a == "--toggle") {
        // Half way: computer sound off (tests switching inputs live).
        let r2 = rec.clone();
        glib::timeout_add_local_once(Duration::from_millis(seconds * 1000 / 2), move || {
            println!("trocando: som do PC desligado");
            r2.set_system_audio(false);
        });
    }
    let r = rec.clone();
    if pause {
        // Record half, pause 2 s, record the other half.
        let half = seconds * 1000 / 2;
        let r2 = rec.clone();
        glib::timeout_add_local_once(Duration::from_millis(half), move || r2.pause());
        let r3 = rec.clone();
        glib::timeout_add_local_once(Duration::from_millis(half + 2000), move || r3.resume());
        glib::timeout_add_local_once(Duration::from_millis(seconds * 1000 + 2000), move || r.stop());
    } else {
        glib::timeout_add_local_once(Duration::from_secs(seconds), move || r.stop());
    }
    main_loop.run();

    if let Some(e) = failed.take() {
        bail!("gravação falhou: {e}");
    }
    println!("gravado: {}", path.display());
    println!("tempo contado: {:.2} s", rec.elapsed().as_secs_f64());
    println!("pico ao vivo: {:.3}", max_level.get());
    analyze(path.to_str().unwrap())
}

/// Prints duration, streams and audio peak of a file.
fn analyze(file: &str) -> Result<()> {
    let path = std::fs::canonicalize(file)?;
    let uri = glib::filename_to_uri(&path, None)?;
    let pipeline = gst::Pipeline::new();
    let decode = gst::ElementFactory::make("uridecodebin").property("uri", uri.as_str()).build()?;
    pipeline.add(&decode)?;

    let peak = Arc::new(Mutex::new(0f32));
    let per_second = Arc::new(Mutex::new(Vec::<f32>::new()));
    let streams = Arc::new(Mutex::new(Vec::<String>::new()));
    let video_size = Arc::new(Mutex::new(None::<(i32, i32)>));

    let pipeline_weak = pipeline.downgrade();
    let (peak2, streams2, size2) = (peak.clone(), streams.clone(), video_size.clone());
    let per_second2 = per_second.clone();
    decode.connect_pad_added(move |_, pad| {
        let Some(pipeline) = pipeline_weak.upgrade() else { return };
        let caps = pad.current_caps().unwrap_or_else(|| pad.query_caps(None));
        let name = caps.structure(0).map(|s| s.name().to_string()).unwrap_or_default();
        streams2.lock().unwrap().push(name.clone());
        if name.starts_with("audio/") {
            let conv = gst::ElementFactory::make("audioconvert").build().unwrap();
            let caps = gst::ElementFactory::make("capsfilter")
                .property("caps", "audio/x-raw,format=F32LE".parse::<gst::Caps>().unwrap())
                .build()
                .unwrap();
            let sink = gst::ElementFactory::make("fakesink").property("sync", false).build().unwrap();
            pipeline.add_many([&conv, &caps, &sink]).unwrap();
            gst::Element::link_many([&conv, &caps, &sink]).unwrap();
            for e in [&conv, &caps, &sink] {
                e.sync_state_with_parent().unwrap();
            }
            let peak = peak2.clone();
            let per_second = per_second2.clone();
            sink.static_pad("sink").unwrap().add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(b) = info.buffer()
                    && let Ok(m) = b.map_readable()
                {
                    let p = m
                        .as_slice()
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]).abs())
                        .fold(0.0, f32::max);
                    let mut g = peak.lock().unwrap();
                    *g = g.max(p);
                    if let Some(pts) = b.pts() {
                        let sec = pts.seconds() as usize;
                        let mut v = per_second.lock().unwrap();
                        if v.len() <= sec {
                            v.resize(sec + 1, 0.0);
                        }
                        v[sec] = v[sec].max(p);
                    }
                }
                gst::PadProbeReturn::Ok
            });
            pad.link(&conv.static_pad("sink").unwrap()).unwrap();
        } else {
            if let Some(s) = caps.structure(0) {
                if let (Ok(w), Ok(h)) = (s.get::<i32>("width"), s.get::<i32>("height")) {
                    *size2.lock().unwrap() = Some((w, h));
                }
            }
            let sink = gst::ElementFactory::make("fakesink").property("sync", false).build().unwrap();
            pipeline.add(&sink).unwrap();
            sink.sync_state_with_parent().unwrap();
            pad.link(&sink.static_pad("sink").unwrap()).unwrap();
        }
    });

    pipeline.set_state(gst::State::Playing)?;
    let bus = pipeline.bus().unwrap();
    let mut duration = None;
    for msg in bus.iter_timed(gst::ClockTime::from_seconds(120)) {
        match msg.view() {
            gst::MessageView::Eos(_) => {
                duration = pipeline.query_position::<gst::ClockTime>();
                break;
            }
            gst::MessageView::Error(e) => {
                pipeline.set_state(gst::State::Null)?;
                bail!("arquivo inválido: {}", e.error());
            }
            _ => {}
        }
    }
    pipeline.set_state(gst::State::Null)?;

    let size = std::fs::metadata(&path)?.len();
    println!("arquivo: {}", path.display());
    println!("tamanho: {} KB", size / 1024);
    println!(
        "duração: {:.2} s",
        duration.map(|d| d.mseconds() as f64 / 1000.0).unwrap_or(-1.0)
    );
    println!("faixas: {:?}", streams.lock().unwrap());
    if let Some((w, h)) = *video_size.lock().unwrap() {
        println!("vídeo: {w}x{h}");
    }
    println!("pico do áudio no arquivo: {:.3}", *peak.lock().unwrap());
    let v: Vec<String> = per_second.lock().unwrap().iter().map(|p| format!("{p:.2}")).collect();
    println!("pico por segundo: [{}]", v.join(", "));
    Ok(())
}

/// Grabs one test frame the same way the area selector grabs the screen.
fn grab(args: &[String]) -> Result<()> {
    let out = args.get(2).ok_or_else(|| anyhow!("faltou OUT.png"))?;
    let node: Option<u32> = args
        .iter()
        .position(|a| a == "--node")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok());
    let source = match node {
        Some(node_id) => crate::recorder::FrameSource::PipeWire { fd: None, node_id },
        None => crate::recorder::FrameSource::Test,
    };
    let frame = crate::recorder::grab_frame(source)?;
    let lit = frame.data.chunks_exact(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 60).count();
    println!("pixels não pretos: {:.1}%", 100.0 * lit as f64 / (frame.data.len() / 4) as f64);
    println!("quadro: {}x{} stride {} bytes {}", frame.width, frame.height, frame.stride, frame.data.len());
    use gtk::prelude::TextureExt;
    frame.into_texture().save_to_png(out)?;
    println!("salvo: {out}");
    Ok(())
}
