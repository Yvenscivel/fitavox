//! The recordings in the output folder: listing, and (in a worker thread)
//! duration and a thumbnail for each one.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use gst::prelude::*;
use gtk::glib;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub modified: SystemTime,
    pub size: u64,
    pub kind: Kind,
}

#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub duration: Option<Duration>,
    pub thumbnail: Option<PathBuf>,
}

const VIDEO_EXT: &[&str] = &["mp4", "webm", "mkv", "mov", "gif"];
const AUDIO_EXT: &[&str] = &["mp3", "ogg", "opus", "wav", "flac", "m4a"];

pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if VIDEO_EXT.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        Some(Kind::Audio)
    } else {
        None
    }
}

/// Recordings in `folder`, newest first. `skip` is a file still being written.
pub fn scan(folder: &Path, skip: Option<&Path>) -> Vec<Item> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut items: Vec<Item> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if Some(path.as_path()) == skip {
                return None;
            }
            let kind = kind_of(&path)?;
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some(Item {
                name: path.file_name()?.to_string_lossy().into_owned(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                size: meta.len(),
                kind,
                path,
            })
        })
        .collect();
    items.sort_by(|a, b| b.modified.cmp(&a.modified));
    items
}

fn cache_key(item: &Item) -> String {
    let mut h = DefaultHasher::new();
    item.path.hash(&mut h);
    item.size.hash(&mut h);
    item.modified.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn thumbs_dir() -> PathBuf {
    glib::user_cache_dir().join("fitavox").join("thumbs")
}

/// Reads duration and makes a thumbnail. Blocking: call from a thread.
pub fn probe(item: &Item) -> Meta {
    let thumb_path = thumbs_dir().join(format!("{}.png", cache_key(item)));
    let want_thumb = item.kind == Kind::Video && !thumb_path.exists();

    let Ok(uri) = glib::filename_to_uri(&item.path, None) else {
        return Meta::default();
    };
    let Ok(playbin) = gst::ElementFactory::make("playbin").property("uri", uri.as_str()).build()
    else {
        return Meta::default();
    };
    for prop in ["audio-sink", "video-sink"] {
        if let Ok(sink) = gst::ElementFactory::make("fakesink").build() {
            playbin.set_property(prop, &sink);
        }
    }

    let mut meta = Meta::default();
    if wait_async_done(&playbin, gst::State::Paused) {
        meta.duration = playbin
            .query_duration::<gst::ClockTime>()
            .map(|d| Duration::from_nanos(d.nseconds()));

        if want_thumb {
            let target = meta
                .duration
                .map(|d| (d / 4).min(Duration::from_secs(2)))
                .unwrap_or_default();
            let _ = playbin.seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                gst::ClockTime::from_nseconds(target.as_nanos() as u64),
            );
            wait_async_done(&playbin, gst::State::Paused);
            let caps = gst::Caps::builder("image/png")
                .field("width", 320i32)
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .build();
            let sample = playbin.emit_by_name::<Option<gst::Sample>>("convert-sample", &[&caps]);
            if let Some(buffer) = sample.as_ref().and_then(|s| s.buffer())
                && let Ok(map) = buffer.map_readable()
            {
                let _ = std::fs::create_dir_all(thumbs_dir());
                if std::fs::write(&thumb_path, map.as_slice()).is_ok() {
                    meta.thumbnail = Some(thumb_path.clone());
                }
            }
        }
    }
    let _ = playbin.set_state(gst::State::Null);

    if item.kind == Kind::Video && thumb_path.exists() {
        meta.thumbnail = Some(thumb_path);
    }
    meta
}

fn wait_async_done(element: &gst::Element, state: gst::State) -> bool {
    if element.set_state(state).is_err() {
        return false;
    }
    let Some(bus) = element.bus() else { return false };
    for msg in bus.iter_timed(gst::ClockTime::from_seconds(8)) {
        match msg.view() {
            gst::MessageView::AsyncDone(_) => return true,
            gst::MessageView::Error(_) => return false,
            _ => {}
        }
    }
    false
}

pub fn format_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn format_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB", b / 1024.0 / 1024.0 / 1024.0)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else {
        format!("{:.0} KB", (b / 1024.0).max(1.0))
    }
}

pub fn format_date(t: SystemTime) -> String {
    let secs = t
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    glib::DateTime::from_unix_local(secs)
        .and_then(|d| {
            d.format(match crate::i18n::lang() {
                crate::i18n::Lang::En => "%Y-%m-%d · %H:%M",
                _ => "%d/%m/%Y · %H:%M",
            })
        })
        .map(|s| s.to_string())
        .unwrap_or_default()
}
