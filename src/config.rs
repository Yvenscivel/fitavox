//! User settings, stored as JSON in ~/.config/fitavox/settings.json.

use crate::i18n::tr;
use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Screen,
    Area,
    Window,
    AudioOnly,
}

impl Mode {
    pub fn records_video(self) -> bool {
        self != Mode::AudioOnly
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VideoFormat {
    Mp4,
    Webm,
    Mkv,
}

impl VideoFormat {
    pub const ALL: [VideoFormat; 3] = [VideoFormat::Mp4, VideoFormat::Webm, VideoFormat::Mkv];

    pub fn extension(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "mp4",
            VideoFormat::Webm => "webm",
            VideoFormat::Mkv => "mkv",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "MP4 (H.264)",
            VideoFormat::Webm => "WebM (VP8)",
            VideoFormat::Mkv => "Matroska (H.264)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioFormat {
    Mp3,
    Opus,
    Wav,
}

impl AudioFormat {
    pub const ALL: [AudioFormat; 3] = [AudioFormat::Mp3, AudioFormat::Opus, AudioFormat::Wav];

    pub fn extension(self) -> &'static str {
        match self {
            AudioFormat::Mp3 => "mp3",
            AudioFormat::Opus => "ogg",
            AudioFormat::Wav => "wav",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AudioFormat::Mp3 => "MP3",
            AudioFormat::Opus => "Ogg Opus",
            AudioFormat::Wav => tr("WAV (sem compressão)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Quality {
    FullHd,
    Hd,
    Sd,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::FullHd, Quality::Hd, Quality::Sd];

    /// Largest output height; smaller sources keep their size.
    pub fn max_height(self) -> i32 {
        match self {
            Quality::FullHd => 1080,
            Quality::Hd => 720,
            Quality::Sd => 480,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::FullHd => "Full HD (1080p)",
            Quality::Hd => "HD (720p)",
            Quality::Sd => "SD (480p)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Quality::FullHd => "Full HD",
            Quality::Hd => "HD",
            Quality::Sd => "SD",
        }
    }
}

/// An area of a monitor, as fractions (0..1) of its width and height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AreaFraction {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub system_audio: bool,
    pub microphone: bool,
    pub show_cursor: bool,
    pub video_format: VideoFormat,
    pub quality: Quality,
    pub audio_format: AudioFormat,
    pub framerate: u32,
    pub delay_seconds: u32,
    pub folder: Option<PathBuf>,
    pub ask_screen_every_time: bool,
    /// Hide the main window while recording the full screen.
    pub hide_window_on_screen: bool,
    pub restore_token: Option<String>,
    pub last_area: Option<AreaFraction>,
    /// "en", "pt" or "es"; `None` follows the system.
    pub language: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Screen,
            system_audio: true,
            microphone: true,
            show_cursor: true,
            video_format: VideoFormat::Mp4,
            quality: Quality::FullHd,
            audio_format: AudioFormat::Mp3,
            framerate: 30,
            delay_seconds: 3,
            folder: None,
            ask_screen_every_time: true,
            hide_window_on_screen: true,
            restore_token: None,
            last_area: None,
            language: None,
        }
    }
}

fn settings_path() -> PathBuf {
    gtk::glib::user_config_dir()
        .join("fitavox")
        .join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        migrate_old_name();
        fs::read_to_string(settings_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(err) = fs::write(&path, text) {
                    eprintln!("Could not save settings: {err}");
                }
            }
            Err(err) => eprintln!("Could not encode settings: {err}"),
        }
    }

    /// Folder where recordings are written and listed.
    pub fn folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(default_folder)
    }
}

pub fn default_folder() -> PathBuf {
    let videos = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Videos)
        .unwrap_or_else(|| gtk::glib::home_dir().join("Videos"));
    videos.join("Fitavox")
}

/// Fitavox used to be called "YA Screen Recorder": carry over its settings
/// and its recordings folder the first time Fitavox runs.
fn migrate_old_name() {
    let new_cfg = settings_path();
    let old_cfg = gtk::glib::user_config_dir().join("ya-screen-recorder").join("settings.json");
    if !new_cfg.exists() && old_cfg.exists() {
        if let Some(dir) = new_cfg.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::copy(&old_cfg, &new_cfg);
    }
    let new_folder = default_folder();
    if let Some(videos) = new_folder.parent() {
        let old_folder = videos.join("YA Screen Recorder");
        if old_folder.is_dir() && !new_folder.exists() {
            if let Err(e) = fs::rename(&old_folder, &new_folder) {
                eprintln!("Could not move the old recordings folder: {e}");
            }
        }
    }
}
