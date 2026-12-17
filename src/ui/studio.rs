//! The main window and the recording flow. Visual identity: a tape deck,
//! with a black display, spinning reels, physical keys and one signal
//! orange.

use crate::i18n::tr;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use anyhow::Result;
use gtk::{gdk, gio, glib};

use super::{
    area,
    controls::ControlBar,
    deck::{self, Reels},
    prefs,
    visualizer::Visualizer,
};
use crate::{
    config::{Mode, Settings},
    library::{self, Item, Kind, Meta},
    portal::{self, PortalSession},
    recorder::{self, Output, RecEvent, RecState, RecordSpec, Recorder, VideoSource},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Preparing,
    Countdown,
    Recording,
    Saving,
}

struct Active {
    recorder: Recorder,
    portal: Option<PortalSession>,
}

struct RowWidgets {
    thumb: gtk::Picture,
    meta: gtk::Label,
    item: Item,
}

pub struct Inner {
    app: adw::Application,
    settings: Rc<RefCell<Settings>>,
    pub window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    modes: Vec<(Mode, gtk::ToggleButton)>,
    sys_key: gtk::ToggleButton,
    mic_key: gtk::ToggleButton,
    cursor_key: gtk::ToggleButton,
    status: gtk::Label,
    status_led: gtk::Box,
    timecode: gtk::Label,
    info: gtk::Label,
    reels: Reels,
    viz: Visualizer,
    rec_button: gtk::Button,
    rec_label: gtk::Label,
    rec_hint: gtk::Label,
    pause_reveal: gtk::Revealer,
    pause_button: gtk::Button,
    tab_videos: gtk::ToggleButton,
    tab_audios: gtk::ToggleButton,
    lib_stack: gtk::Stack,
    video_list: gtk::ListBox,
    audio_list: gtk::ListBox,
    controls: ControlBar,
    phase: Cell<Phase>,
    active: RefCell<Option<Active>>,
    countdown_cancelled: Cell<bool>,
    meta_cache: RefCell<HashMap<PathBuf, Meta>>,
    rows: RefCell<HashMap<PathBuf, RowWidgets>>,
    folder_monitor: RefCell<Option<gio::FileMonitor>>,
    refresh_queued: Cell<bool>,
    ticker: RefCell<Option<glib::SourceId>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
}

#[derive(Clone)]
pub struct Studio(pub Rc<Inner>);

impl std::ops::Deref for Studio {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

// ---------------------------------------------------------------- building

/// One frame of the shared screen, as a texture (in a worker thread).
async fn grab_screen(stream: &portal::ScreenStream) -> Option<gdk::Texture> {
    let fd = stream.fd.try_clone().ok()?;
    let node_id = stream.node_id;
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(recorder::grab_frame(recorder::FrameSource::PipeWire { fd: Some(fd), node_id }));
    });
    match rx.recv().await.ok()? {
        Ok(frame) => Some(frame.into_texture()),
        Err(e) => {
            eprintln!("Could not grab the screen: {e:#}");
            None
        }
    }
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    for c in classes {
        l.add_css_class(c);
    }
    l.set_xalign(0.0);
    l
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Screen => tr("Tela inteira"),
        Mode::Area => tr("Área da tela"),
        Mode::Window => tr("Uma janela"),
        Mode::AudioOnly => tr("Só áudio"),
    }
}

/// A square "hardware" key: number in the corner, icon, short caption.
fn mode_key(num: &str, icon: &str, caption: &str) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::new();
    b.add_css_class("key");
    b.add_css_class("mode-key");
    let v = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    top.append(&label(num, &["key-num"]));
    v.append(&top);
    let img = gtk::Image::from_icon_name(icon);
    img.set_pixel_size(22);
    img.set_halign(gtk::Align::Start);
    img.set_vexpand(true);
    img.set_valign(gtk::Align::End);
    v.append(&img);
    v.append(&label(caption, &["key-label"]));
    b.set_child(Some(&v));
    b
}

/// An input key with a status LED.
fn led_key(icon: &str, caption: &str) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::new();
    b.add_css_class("key");
    b.add_css_class("led-key");
    let v = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let img = gtk::Image::from_icon_name(icon);
    img.set_pixel_size(18);
    img.set_hexpand(true);
    img.set_halign(gtk::Align::Start);
    top.append(&img);
    let led = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    led.add_css_class("led");
    led.set_valign(gtk::Align::Start);
    top.append(&led);
    v.append(&top);
    let l = label(caption, &["key-label"]);
    l.set_vexpand(true);
    l.set_valign(gtk::Align::End);
    v.append(&l);
    b.set_child(Some(&v));
    b
}

fn section(title: &str, child: &impl IsA<gtk::Widget>) -> gtk::Box {
    let v = gtk::Box::new(gtk::Orientation::Vertical, 8);
    v.append(&label(title, &["section-title"]));
    v.append(child);
    v
}

fn timecode(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

impl Studio {
    pub fn new(app: &adw::Application) -> Self {
        let settings = Rc::new(RefCell::new(Settings::load()));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Fitavox")
            .default_width(1020)
            .default_height(760)
            .width_request(860)
            .height_request(640)
            .build();
        window.add_css_class("deck");

        // ---- header: wordmark + barcode
        let header = adw::HeaderBar::new();
        header.add_css_class("deck-header");
        // Wordmark: the logo, then "FITA" on an orange tag and "VOX".
        let logo = gtk::Image::from_icon_name(crate::APP_ID);
        logo.set_pixel_size(26);
        let fita = gtk::Label::new(Some("FITA"));
        fita.add_css_class("wordmark-tag");
        let vox = gtk::Label::new(Some("VOX"));
        vox.add_css_class("wordmark");
        let word = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        word.set_valign(gtk::Align::Center);
        word.append(&fita);
        word.append(&vox);
        let brand = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        brand.append(&logo);
        brand.append(&word);
        brand.append(&deck::barcode(64, 14));
        brand.set_margin_start(6);
        header.pack_start(&brand);
        header.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        let menu = gio::Menu::new();
        menu.append(Some(tr("Ajustes")), Some("app.preferences"));
        menu.append(Some(tr("Abrir pasta das gravações")), Some("app.open-folder"));
        menu.append(Some(tr("Sobre o Fitavox")), Some("app.about"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .tooltip_text(tr("Menu"))
            .primary(true)
            .build();
        header.pack_end(&menu_button);

        // ---- display
        let reels = Reels::new(210, 92);
        reels.area.set_valign(gtk::Align::Center);

        let status_led = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        status_led.add_css_class("status-led");
        status_led.set_valign(gtk::Align::Center);
        let status = label(tr("PRONTO"), &["status"]);
        let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        status_row.append(&status_led);
        status_row.append(&status);
        let timecode_label = label("00:00:00", &["timecode"]);
        let info = label("", &["display-info"]);
        info.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let viz = Visualizer::new(64, 420, 34);
        viz.area.set_halign(gtk::Align::Start);
        let readout = gtk::Box::new(gtk::Orientation::Vertical, 4);
        readout.set_hexpand(true);
        readout.set_valign(gtk::Align::Center);
        readout.append(&status_row);
        readout.append(&timecode_label);
        readout.append(&info);
        readout.append(&viz.area);

        let rec_label = gtk::Label::new(Some("REC"));
        rec_label.add_css_class("rec-text");
        let rec_button = gtk::Button::new();
        rec_button.add_css_class("rec-key");
        rec_button.set_child(Some(&rec_label));
        rec_button.set_tooltip_text(Some(tr("Começar a gravar")));
        rec_button.set_valign(gtk::Align::Center);
        let pause_button = gtk::Button::from_icon_name("media-playback-pause-symbolic");
        pause_button.add_css_class("key");
        pause_button.add_css_class("pause-key");
        pause_button.set_tooltip_text(Some(tr("Pausar")));
        pause_button.set_action_name(Some("app.toggle-pause"));
        pause_button.set_valign(gtk::Align::Center);
        let pause_reveal = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .transition_duration(260)
            .child(&pause_button)
            .build();
        let rec_hint = label("CTRL+SHIFT+ALT+R", &["hint"]);
        rec_hint.set_halign(gtk::Align::Center);
        rec_hint.set_xalign(0.5);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::Center);
        buttons.append(&pause_reveal);
        buttons.append(&rec_button);
        let rec_col = gtk::Box::new(gtk::Orientation::Vertical, 10);
        rec_col.set_valign(gtk::Align::Center);
        rec_col.append(&buttons);
        rec_col.append(&rec_hint);

        let display = gtk::Box::new(gtk::Orientation::Horizontal, 26);
        display.add_css_class("display");
        display.append(&reels.area);
        display.append(&readout);
        display.append(&rec_col);

        // ---- keys
        let modes: Vec<(Mode, gtk::ToggleButton)> = vec![
            (Mode::Screen, mode_key("01", "video-single-display-symbolic", tr("TELA"))),
            (Mode::Area, mode_key("02", "fitavox-area-symbolic", tr("ÁREA"))),
            (Mode::Window, mode_key("03", "focus-windows-symbolic", tr("JANELA"))),
            (Mode::AudioOnly, mode_key("04", "audio-x-generic-symbolic", tr("SÓ ÁUDIO"))),
        ];
        let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        mode_row.set_homogeneous(true);
        for (i, (_, b)) in modes.iter().enumerate() {
            if i > 0 {
                b.set_group(Some(&modes[0].1));
            }
            mode_row.append(b);
        }
        let sys_key = led_key("audio-speakers-symbolic", tr("SOM DO PC"));
        let mic_key = led_key("audio-input-microphone-symbolic", tr("MICROFONE"));
        let cursor_key = led_key("input-mouse-symbolic", "CURSOR");
        let input_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        input_row.set_homogeneous(true);
        input_row.append(&sys_key);
        input_row.append(&mic_key);
        input_row.append(&cursor_key);
        let settings_key = gtk::Button::new();
        settings_key.add_css_class("key");
        settings_key.add_css_class("led-key");
        settings_key.set_action_name(Some("app.preferences"));
        {
            let v = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let img = gtk::Image::from_icon_name("emblem-system-symbolic");
            img.set_pixel_size(18);
            img.set_halign(gtk::Align::Start);
            v.append(&img);
            let l = label(tr("AJUSTES"), &["key-label"]);
            l.set_vexpand(true);
            l.set_valign(gtk::Align::End);
            v.append(&l);
            settings_key.set_child(Some(&v));
        }

        let mode_section = section(tr("MODO"), &mode_row);
        mode_section.set_hexpand(true);
        let input_section = section(tr("ENTRADAS"), &input_row);
        input_section.set_hexpand(true);
        let set_section = section("", &settings_key);
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, 22);
        // Keys keep their natural height; the library takes the spare room.
        keys.set_vexpand(false);
        keys.append(&mode_section);
        keys.append(&input_section);
        keys.append(&set_section);

        // ---- library
        let tab_videos = gtk::ToggleButton::with_label(tr("VÍDEO"));
        let tab_audios = gtk::ToggleButton::with_label(tr("ÁUDIO"));
        for t in [&tab_videos, &tab_audios] {
            t.add_css_class("key");
            t.add_css_class("tab-key");
        }
        tab_audios.set_group(Some(&tab_videos));
        tab_videos.set_active(true);
        let lib_title = label(tr("GRAVAÇÕES"), &["section-title"]);
        lib_title.set_valign(gtk::Align::Center);
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let folder_btn = gtk::Button::from_icon_name("folder-open-symbolic");
        folder_btn.add_css_class("icon-key");
        folder_btn.set_tooltip_text(Some(tr("Abrir pasta")));
        folder_btn.set_action_name(Some("app.open-folder"));
        let refresh_btn = gtk::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.add_css_class("icon-key");
        refresh_btn.set_tooltip_text(Some(tr("Atualizar")));
        let lib_header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        lib_header.append(&lib_title);
        lib_header.append(&spacer);
        lib_header.append(&tab_videos);
        lib_header.append(&tab_audios);
        lib_header.append(&folder_btn);
        lib_header.append(&refresh_btn);

        let make_list = |text: &str| {
            let list = gtk::ListBox::new();
            list.add_css_class("tape-list");
            list.set_selection_mode(gtk::SelectionMode::None);
            let empty = gtk::Box::new(gtk::Orientation::Vertical, 6);
            empty.set_valign(gtk::Align::Center);
            empty.set_margin_top(40);
            empty.set_margin_bottom(40);
            let e1 = gtk::Label::new(Some(text));
            e1.add_css_class("empty-title");
            let e2 = gtk::Label::new(Some(tr("APERTE REC PARA COMEÇAR")));
            e2.add_css_class("hint");
            empty.append(&e1);
            empty.append(&e2);
            list.set_placeholder(Some(&empty));
            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&list)
                .build();
            (list, scroll)
        };
        let (video_list, video_scroll) = make_list(tr("NENHUM VÍDEO AINDA"));
        let (audio_list, audio_scroll) = make_list(tr("NENHUM ÁUDIO AINDA"));
        let lib_stack = gtk::Stack::new();
        lib_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        lib_stack.set_transition_duration(220);
        lib_stack.add_named(&video_scroll, Some("videos"));
        lib_stack.add_named(&audio_scroll, Some("audios"));
        let lib_panel = gtk::Box::new(gtk::Orientation::Vertical, 10);
        lib_panel.add_css_class("panel");
        lib_panel.set_vexpand(true);
        lib_panel.append(&lib_header);
        lib_panel.append(&lib_stack);

        let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
        body.set_margin_start(20);
        body.set_margin_end(20);
        body.set_margin_bottom(18);
        body.set_margin_top(4);
        body.append(&display);
        body.append(&keys);
        body.append(&lib_panel);

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&body));
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&toasts));
        window.set_content(Some(&toolbar));

        let controls = ControlBar::new(app);

        let studio = Studio(Rc::new(Inner {
            app: app.clone(),
            settings,
            window,
            toasts,
            modes,
            sys_key,
            mic_key,
            cursor_key,
            status,
            status_led,
            timecode: timecode_label,
            info,
            reels,
            viz,
            rec_button,
            rec_label,
            rec_hint,
            pause_reveal,
            pause_button,
            tab_videos,
            tab_audios,
            lib_stack,
            video_list,
            audio_list,
            controls,
            phase: Cell::new(Phase::Idle),
            active: RefCell::new(None),
            countdown_cancelled: Cell::new(false),
            meta_cache: RefCell::new(HashMap::new()),
            rows: RefCell::new(HashMap::new()),
            folder_monitor: RefCell::new(None),
            refresh_queued: Cell::new(false),
            ticker: RefCell::new(None),
            hold: RefCell::new(None),
        }));

        studio.load_settings_into_ui();
        studio.connect_signals(&refresh_btn);
        studio.install_actions();
        studio.watch_folder();
        studio.refresh_library();
        studio
    }

    fn connect_signals(&self, refresh_btn: &gtk::Button) {
        for (mode, button) in &self.modes {
            let s = self.clone();
            let mode = *mode;
            button.connect_toggled(move |b| {
                if b.is_active() {
                    s.settings.borrow_mut().mode = mode;
                    s.settings_changed();
                }
            });
        }
        for (key, which) in [(&self.sys_key, 0), (&self.mic_key, 1), (&self.cursor_key, 2)] {
            let s = self.clone();
            key.connect_toggled(move |b| {
                {
                    let mut st = s.settings.borrow_mut();
                    match which {
                        0 => st.system_audio = b.is_active(),
                        1 => st.microphone = b.is_active(),
                        _ => st.show_cursor = b.is_active(),
                    }
                }
                s.settings_changed();
                // While recording, the change is applied right away.
                if let Some(a) = s.active.borrow().as_ref() {
                    match which {
                        0 => a.recorder.set_system_audio(b.is_active()),
                        1 => a.recorder.set_microphone(b.is_active()),
                        _ => {}
                    }
                    let st = s.settings.borrow().clone();
                    s.info.set_label(&Self::recording_info(&st));
                }
            });
        }
        {
            let s = self.clone();
            self.rec_button.connect_clicked(move |_| s.toggle_record());
        }
        {
            let s = self.clone();
            refresh_btn.connect_clicked(move |_| s.refresh_library());
        }
        {
            let s = self.clone();
            self.tab_videos.connect_toggled(move |b| {
                if b.is_active() {
                    s.lib_stack.set_visible_child_name("videos");
                }
            });
        }
        {
            let s = self.clone();
            self.tab_audios.connect_toggled(move |b| {
                if b.is_active() {
                    s.lib_stack.set_visible_child_name("audios");
                }
            });
        }
        {
            let s = self.clone();
            self.window.connect_close_request(move |w| {
                if s.phase.get() == Phase::Idle {
                    // Other (hidden) windows would keep the app alive.
                    s.app.quit();
                    glib::Propagation::Proceed
                } else {
                    // Keep recording; the floating control stays reachable.
                    w.set_visible(false);
                    s.show_controls();
                    glib::Propagation::Stop
                }
            });
        }
    }

    fn install_actions(&self) {
        let add = |name: &str, f: Box<dyn Fn()>| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(move |_, _| f());
            self.app.add_action(&action);
        };
        let s = self.clone();
        add("toggle-record", Box::new(move || s.toggle_record()));
        let s = self.clone();
        add(
            "open-or-stop",
            Box::new(move || match s.phase.get() {
                Phase::Recording => s.stop(),
                Phase::Countdown => s.countdown_cancelled.set(true),
                _ => s.window.present(),
            }),
        );
        let s = self.clone();
        add("stop", Box::new(move || s.stop()));
        let s = self.clone();
        add(
            "toggle-pause",
            Box::new(move || {
                if let Some(a) = s.active.borrow().as_ref() {
                    a.recorder.toggle_pause();
                }
                s.tick();
            }),
        );
        let s = self.clone();
        add(
            "toggle-controls",
            Box::new(move || {
                if s.phase.get() != Phase::Recording {
                    s.window.present();
                } else if s.controls.window.is_visible() {
                    s.controls.window.set_visible(false);
                } else {
                    s.show_controls();
                }
            }),
        );
        let s = self.clone();
        add("toggle-system-audio", Box::new(move || s.sys_key.set_active(!s.sys_key.is_active())));
        let s = self.clone();
        add("toggle-mic", Box::new(move || s.mic_key.set_active(!s.mic_key.is_active())));
        let s = self.clone();
        add("hide-controls", Box::new(move || s.controls.window.set_visible(false)));
        let s = self.clone();
        add("preferences", Box::new(move || s.open_preferences()));
        let s = self.clone();
        add("open-folder", Box::new(move || s.open_folder()));
        let s = self.clone();
        add("about", Box::new(move || s.show_about()));
        let s = self.clone();
        add(
            "restart",
            Box::new(move || {
                if s.phase.get() != Phase::Idle {
                    return;
                }
                // Start a new copy once this one has gone, then quit.
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new("sh")
                        .arg("-c")
                        .arg("sleep 1; exec \"$0\"")
                        .arg(exe)
                        .spawn();
                }
                s.app.quit();
            }),
        );
    }

    // ---------------------------------------------------------- settings

    fn load_settings_into_ui(&self) {
        let st = self.settings.borrow().clone();
        for (mode, b) in &self.modes {
            b.set_active(*mode == st.mode);
        }
        self.sys_key.set_active(st.system_audio);
        self.mic_key.set_active(st.microphone);
        self.cursor_key.set_active(st.show_cursor);
        self.update_setup_view();
    }

    fn settings_changed(&self) {
        self.settings.borrow().save();
        self.update_setup_view();
    }

    /// The cursor is set when GNOME starts sharing the screen, so it can
    /// only change before recording.
    fn update_cursor_key(&self, st: &Settings) {
        let idle = self.phase.get() == Phase::Idle;
        self.cursor_key.set_sensitive(idle && st.mode.records_video());
        self.cursor_key.set_tooltip_text(Some(if !st.mode.records_video() {
            tr("Sem vídeo, sem cursor")
        } else if idle {
            tr("Mostrar o cursor no vídeo")
        } else {
            tr("O cursor só pode ser trocado antes de começar a gravar")
        }));
    }

    fn setup_info(st: &Settings) -> String {
        let mut parts: Vec<String> = vec![mode_name(st.mode).to_uppercase()];
        if st.mode.records_video() {
            parts.push(st.video_format.extension().to_uppercase());
            parts.push(st.quality.short().to_uppercase());
            parts.push(format!("{} FPS", st.framerate));
        } else {
            parts.push(st.audio_format.extension().to_uppercase());
        }
        let src = match (st.system_audio, st.microphone) {
            (true, true) => "PC + MIC",
            (true, false) => tr("SOM DO PC"),
            (false, true) => "MIC",
            (false, false) => tr("SEM SOM"),
        };
        parts.push(src.into());
        if st.delay_seconds > 0 {
            parts.push(format!("{} {} S", tr("CONTAGEM"), st.delay_seconds));
        }
        parts.join(" · ")
    }

    fn update_setup_view(&self) {
        let st = self.settings.borrow().clone();
        self.update_cursor_key(&st);
        if self.phase.get() == Phase::Idle {
            self.info.set_label(&Self::setup_info(&st));
        }
        let blocked = st.mode == Mode::AudioOnly && !st.system_audio && !st.microphone;
        if self.phase.get() == Phase::Idle {
            self.rec_button.set_sensitive(!blocked);
        }
        self.rec_hint.set_label(if blocked {
            tr("LIGUE O SOM DO PC OU O MIC")
        } else {
            "CTRL+SHIFT+ALT+R"
        });
    }

    fn open_preferences(&self) {
        let s = self.clone();
        let old_folder = self.settings.borrow().folder();
        let on_change: Rc<dyn Fn()> = Rc::new(move || {
            s.settings_changed();
            if s.settings.borrow().folder() != old_folder {
                s.watch_folder();
                s.refresh_library();
            }
        });
        prefs::show(&self.window, self.settings.clone(), on_change);
    }

    // ---------------------------------------------------------- recording

    fn set_phase(&self, phase: Phase) {
        self.phase.set(phase);
        let (status, rec, live) = match phase {
            Phase::Idle => (tr("PRONTO"), "REC", false),
            Phase::Preparing => (tr("PREPARANDO"), "REC", false),
            Phase::Countdown => (tr("CONTAGEM"), tr("PARAR"), false),
            Phase::Recording => (tr("GRAVANDO"), "STOP", true),
            Phase::Saving => (tr("SALVANDO"), "STOP", false),
        };
        self.status.set_label(status);
        self.rec_label.set_label(rec);
        self.pause_reveal.set_reveal_child(phase == Phase::Recording);
        for w in [self.status_led.upcast_ref::<gtk::Widget>(), self.timecode.upcast_ref()] {
            if live {
                w.add_css_class("live");
            } else {
                w.remove_css_class("live");
                w.remove_css_class("paused");
            }
        }
        if live {
            self.rec_button.add_css_class("recording");
        } else {
            self.rec_button.remove_css_class("recording");
        }
        self.reels.set_running(live);
        self.rec_button.set_sensitive(matches!(phase, Phase::Idle | Phase::Countdown | Phase::Recording));
        for (_, b) in &self.modes {
            b.set_sensitive(phase == Phase::Idle);
        }
        let st = self.settings.borrow().clone();
        self.update_cursor_key(&st);
        if phase == Phase::Idle {
            self.timecode.set_label("00:00:00");
            self.viz.clear();
            self.update_setup_view();
        }
    }

    pub fn toggle_record(&self) {
        match self.phase.get() {
            Phase::Idle => self.start(),
            Phase::Recording => self.stop(),
            Phase::Countdown => self.countdown_cancelled.set(true),
            _ => {}
        }
    }

    fn start(&self) {
        let st = self.settings.borrow().clone();
        if st.mode == Mode::AudioOnly && !st.system_audio && !st.microphone {
            self.toast(tr("Ligue o som do PC ou o microfone para gravar só áudio"));
            return;
        }
        self.set_phase(Phase::Preparing);
        let s = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = s.start_flow(st).await {
                eprintln!("start failed: {err:#}");
                s.toast(&format!("{err}"));
                s.back_to_idle();
            }
        });
    }

    async fn start_flow(&self, st: Settings) -> Result<()> {
        let mut stream = None;
        let mut monitor = None;
        let mut crop = None;

        if st.mode.records_video() {
            let req = portal::Request {
                window_mode: st.mode == Mode::Window,
                show_cursor: st.show_cursor,
                restore_token: st.restore_token.clone(),
                remember: !st.ask_screen_every_time,
            };
            let parent: &gtk::Window = self.window.upcast_ref();
            let Some(s) = portal::request_stream(Some(parent), req).await? else {
                self.back_to_idle();
                return Ok(());
            };
            if !st.ask_screen_every_time && s.restore_token.is_some() {
                self.settings.borrow_mut().restore_token = s.restore_token.clone();
                self.settings.borrow().save();
            }
            if st.mode != Mode::Window {
                monitor = portal::monitor_for(s.position);
            }
            if st.mode == Mode::Area {
                // A still picture of the screen to draw the area on.
                let background = grab_screen(&s).await;
                match area::select_area(&self.app, monitor.clone(), st.last_area, background).await {
                    Some(a) => {
                        crop = Some(a);
                        self.settings.borrow_mut().last_area = Some(a);
                        self.settings.borrow().save();
                    }
                    None => {
                        s.portal.close();
                        self.back_to_idle();
                        return Ok(());
                    }
                }
                self.window.present();
            }
            stream = Some(s);
        }

        if st.delay_seconds > 0 && !self.countdown(st.delay_seconds, &st).await {
            if let Some(s) = stream {
                s.portal.close();
            }
            self.back_to_idle();
            return Ok(());
        }

        // The window must not end up in the video: hide it and give the
        // compositor a moment before the first frame is taken.
        if Self::hides_window(&st) {
            self.window.set_visible(false);
            glib::timeout_future(Duration::from_millis(450)).await;
        }

        let folder = st.folder();
        let (output, ext) = if st.mode.records_video() {
            (Output::Video(st.video_format), st.video_format.extension())
        } else {
            (Output::Audio(st.audio_format), st.audio_format.extension())
        };
        let path = recorder::new_file_path(&folder, ext, !st.mode.records_video());

        let (video, portal) = match stream {
            Some(s) => (
                Some(VideoSource::PipeWire { fd: Some(s.fd), node_id: s.node_id, crop }),
                Some(s.portal),
            ),
            None => (None, None),
        };

        let recorder = match Recorder::new(RecordSpec {
            video,
            system_audio: st.system_audio,
            microphone: st.microphone,
            framerate: st.framerate,
            max_height: st.quality.max_height(),
            output,
            path,
        }) {
            Ok(r) => r,
            Err(e) => {
                if let Some(p) = &portal {
                    p.close();
                }
                return Err(e);
            }
        };
        {
            let s = self.clone();
            recorder.connect_event(move |ev| s.on_recorder_event(ev));
        }
        if let Err(e) = recorder.start() {
            if let Some(p) = &portal {
                p.close();
            }
            return Err(e);
        }
        if let Some(p) = &portal {
            let s = self.clone();
            p.connect_closed(move || s.stop());
        }

        self.active.replace(Some(Active { recorder, portal }));
        self.hold.replace(Some(self.app.hold()));
        self.info.set_label(&Self::recording_info(&st));
        self.set_phase(Phase::Recording);
        self.controls.reset();
        self.viz.clear();
        self.start_ticker();

        // Floating control: shown when it can't end up in the video. On a
        // recorded screen it only appears on request (shortcut or dock).
        if matches!(st.mode, Mode::AudioOnly | Mode::Window) {
            self.show_controls();
        }
        Ok(())
    }

    /// What is being recorded, for the display while recording.
    fn recording_info(st: &Settings) -> String {
        let src = match (st.system_audio, st.microphone) {
            (true, true) => "PC + MIC",
            (true, false) => tr("SOM DO PC"),
            (false, true) => "MIC",
            (false, false) => tr("SEM SOM"),
        };
        match st.mode {
            Mode::AudioOnly => format!("{} · {src} · {}", tr("SÓ ÁUDIO"), st.audio_format.label().to_uppercase()),
            m => format!(
                "{} · {} · {} · {src}",
                mode_name(m).to_uppercase(),
                st.quality.short().to_uppercase(),
                st.video_format.extension().to_uppercase()
            ),
        }
    }

    /// The main window hides only when it would end up in the video.
    fn hides_window(st: &Settings) -> bool {
        st.mode == Mode::Screen && st.hide_window_on_screen
    }

    async fn countdown(&self, seconds: u32, st: &Settings) -> bool {
        self.countdown_cancelled.set(false);
        self.set_phase(Phase::Countdown);
        self.info.set_label(match st.mode {
            Mode::AudioOnly => tr("PREPARANDO A GRAVAÇÃO DE ÁUDIO"),
            Mode::Area => tr("DEIXE ESTA JANELA FORA DA ÁREA"),
            Mode::Window => tr("SÓ A JANELA ESCOLHIDA ENTRA NO VÍDEO"),
            Mode::Screen if Self::hides_window(st) => tr("A JANELA SOME QUANDO A GRAVAÇÃO COMEÇAR"),
            Mode::Screen => tr("ESTA JANELA VAI APARECER NO VÍDEO"),
        });
        for n in (1..=seconds).rev() {
            self.timecode.set_label(&format!("-00:00:{n:02}"));
            let target = adw::PropertyAnimationTarget::new(&self.timecode, "opacity");
            let anim = adw::TimedAnimation::new(&self.timecode, 0.15, 1.0, 420, target);
            anim.set_easing(adw::Easing::EaseOutCubic);
            anim.play();
            for _ in 0..10 {
                glib::timeout_future(Duration::from_millis(100)).await;
                if self.countdown_cancelled.get() {
                    self.timecode.set_opacity(1.0);
                    return false;
                }
            }
        }
        self.timecode.set_opacity(1.0);
        true
    }

    pub fn stop(&self) {
        if self.phase.get() != Phase::Recording {
            return;
        }
        self.set_phase(Phase::Saving);
        self.controls.window.set_visible(false);
        if let Some(a) = self.active.borrow().as_ref() {
            a.recorder.stop();
        }
        if !self.window.is_visible() {
            self.window.present();
        }
    }

    fn on_recorder_event(&self, ev: RecEvent) {
        if let Some(active) = self.active.take()
            && let Some(p) = active.portal
        {
            p.close();
        }
        self.stop_ticker();
        self.hold.replace(None);
        self.controls.window.set_visible(false);
        self.window.present();
        self.set_phase(Phase::Idle);

        match ev {
            RecEvent::Finished(path) => {
                let kind = library::kind_of(&path).unwrap_or(Kind::Video);
                if kind == Kind::Audio {
                    self.tab_audios.set_active(true);
                } else {
                    self.tab_videos.set_active(true);
                }
                self.refresh_library();
                let toast = adw::Toast::builder()
                    .title(tr("Gravação salva"))
                    .button_label(tr("Abrir"))
                    .timeout(6)
                    .build();
                let s = self.clone();
                toast.connect_button_clicked(move |_| s.play(&path));
                self.toasts.add_toast(toast);
            }
            RecEvent::Failed(err) => {
                self.refresh_library();
                self.toast(&format!("{}: {err}", tr("A gravação falhou")));
            }
        }
    }

    fn back_to_idle(&self) {
        self.set_phase(Phase::Idle);
        if !self.window.is_visible() {
            self.window.present();
        }
    }

    fn start_ticker(&self) {
        self.stop_ticker();
        let s = self.clone();
        let id = glib::timeout_add_local(Duration::from_millis(80), move || {
            s.tick();
            glib::ControlFlow::Continue
        });
        self.ticker.replace(Some(id));
    }

    fn stop_ticker(&self) {
        if let Some(id) = self.ticker.take() {
            id.remove();
        }
    }

    fn tick(&self) {
        let active = self.active.borrow();
        let Some(a) = active.as_ref() else { return };
        let elapsed = a.recorder.elapsed();
        let paused = a.recorder.state() == RecState::Paused;
        let level = a.recorder.level();
        self.timecode.set_label(&timecode(elapsed));
        self.controls.update(elapsed, level, paused);
        if paused {
            self.status.set_label(tr("PAUSA"));
            self.status_led.add_css_class("paused");
            self.timecode.add_css_class("paused");
            self.pause_button.set_icon_name("media-playback-start-symbolic");
            self.pause_button.set_tooltip_text(Some(tr("Continuar")));
            self.reels.set_running(false);
            self.viz.push(0.0);
        } else {
            self.status.set_label(tr("GRAVANDO"));
            self.status_led.remove_css_class("paused");
            self.timecode.remove_css_class("paused");
            self.pause_button.set_icon_name("media-playback-pause-symbolic");
            self.pause_button.set_tooltip_text(Some(tr("Pausar")));
            self.reels.set_running(true);
            self.viz.push(level);
        }
    }

    /// Shows the floating control. It stays until hidden with the eye
    /// button or the shortcut.
    fn show_controls(&self) {
        self.controls.window.present();
    }

    // ---------------------------------------------------------- library

    fn watch_folder(&self) {
        let folder = self.settings.borrow().folder();
        let _ = std::fs::create_dir_all(&folder);
        let file = gio::File::for_path(&folder);
        match file.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, None::<&gio::Cancellable>)
        {
            Ok(monitor) => {
                let s = self.clone();
                monitor.connect_changed(move |_, _, _, _| s.queue_refresh());
                self.folder_monitor.replace(Some(monitor));
            }
            Err(e) => eprintln!("Cannot watch folder: {e}"),
        }
    }

    fn queue_refresh(&self) {
        if self.refresh_queued.replace(true) {
            return;
        }
        let s = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(700), move || {
            s.refresh_queued.set(false);
            s.refresh_library();
        });
    }

    pub fn refresh_library(&self) {
        let folder = self.settings.borrow().folder();
        let recording = self.active.borrow().as_ref().map(|a| a.recorder.path().clone());
        let items = library::scan(&folder, recording.as_deref());

        for list in [&self.video_list, &self.audio_list] {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
        }
        self.rows.borrow_mut().clear();

        let (mut nv, mut na) = (0, 0);
        let mut missing = Vec::new();
        for item in items {
            let meta = self.meta_cache.borrow().get(&item.path).cloned();
            if meta.is_none() {
                missing.push(item.clone());
            }
            let index = match item.kind {
                Kind::Video => nv + 1,
                Kind::Audio => na + 1,
            };
            let row = self.build_row(&item, meta.as_ref(), index);
            match item.kind {
                Kind::Video => {
                    nv += 1;
                    self.video_list.append(&row);
                }
                Kind::Audio => {
                    na += 1;
                    self.audio_list.append(&row);
                }
            }
        }
        self.tab_videos.set_label(&format!("{} {nv:02}", tr("VÍDEO")));
        self.tab_audios.set_label(&format!("{} {na:02}", tr("ÁUDIO")));

        if !missing.is_empty() {
            let (tx, rx) = async_channel::unbounded::<(PathBuf, Meta)>();
            std::thread::spawn(move || {
                for item in missing {
                    let meta = library::probe(&item);
                    if tx.send_blocking((item.path.clone(), meta)).is_err() {
                        break;
                    }
                }
            });
            let s = self.clone();
            glib::spawn_future_local(async move {
                while let Ok((path, meta)) = rx.recv().await {
                    s.apply_meta(&path, &meta);
                    s.meta_cache.borrow_mut().insert(path, meta);
                }
            });
        }
    }

    fn row_meta(item: &Item, duration: Option<Duration>) -> String {
        let d = duration.map(library::format_duration).unwrap_or_else(|| "--:--".into());
        format!("{d}   {}   {}", library::format_size(item.size), library::format_date(item.modified))
    }

    fn apply_meta(&self, path: &Path, meta: &Meta) {
        let rows = self.rows.borrow();
        let Some(r) = rows.get(path) else { return };
        r.meta.set_label(&Self::row_meta(&r.item, meta.duration));
        if let Some(t) = &meta.thumbnail {
            r.thumb.set_filename(Some(t));
            r.thumb.set_visible(true);
        }
    }

    fn build_row(&self, item: &Item, meta: Option<&Meta>, index: usize) -> gtk::ListBoxRow {
        let num = label(&format!("{index:02}"), &["row-num"]);
        num.set_valign(gtk::Align::Center);

        let thumb = gtk::Picture::new();
        thumb.set_content_fit(gtk::ContentFit::Cover);
        thumb.set_can_shrink(true);
        thumb.set_visible(false);
        let icon = gtk::Image::from_icon_name(match item.kind {
            Kind::Video => "camera-video-symbolic",
            Kind::Audio => "audio-x-generic-symbolic",
        });
        icon.set_pixel_size(18);
        icon.set_vexpand(true);
        let base = gtk::Box::new(gtk::Orientation::Vertical, 0);
        base.set_size_request(96, 54);
        base.append(&icon);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&base));
        overlay.add_overlay(&thumb);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("thumb");
        if item.kind == Kind::Audio {
            frame.add_css_class("audio");
        }
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.set_valign(gtk::Align::Center);
        frame.append(&overlay);

        let title = label(&item.name, &["row-title"]);
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let meta_label = label(&Self::row_meta(item, None), &["row-meta"]);
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 5);
        texts.set_valign(gtk::Align::Center);
        texts.set_hexpand(true);
        texts.append(&title);
        texts.append(&meta_label);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        actions.add_css_class("row-actions");
        actions.set_valign(gtk::Align::Center);
        let mk = |icon: &str, tip: &str| {
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("icon-key");
            b.set_tooltip_text(Some(tip));
            actions.append(&b);
            b
        };
        let play = mk("media-playback-start-symbolic", tr("Reproduzir"));
        play.add_css_class("play");
        let show = mk("folder-open-symbolic", tr("Mostrar na pasta"));
        let rename = mk("document-edit-symbolic", tr("Renomear"));
        let delete = mk("user-trash-symbolic", tr("Mover para a lixeira"));

        let path = item.path.clone();
        for (button, what) in [(&play, 0), (&show, 1), (&rename, 2), (&delete, 3)] {
            let s = self.clone();
            let p = path.clone();
            button.connect_clicked(move |_| match what {
                0 => s.play(&p),
                1 => s.show_in_folder(&p),
                2 => s.rename(&p),
                _ => s.trash(&p),
            });
        }

        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        row_box.add_css_class("tape-row");
        row_box.append(&num);
        row_box.append(&frame);
        row_box.append(&texts);
        row_box.append(&actions);
        let row = gtk::ListBoxRow::new();
        row.set_activatable(false);
        row.set_child(Some(&row_box));

        let widgets = RowWidgets { thumb, meta: meta_label, item: item.clone() };
        self.rows.borrow_mut().insert(path.clone(), widgets);
        if let Some(m) = meta {
            self.apply_meta(&path, m);
        }
        row
    }

    fn play(&self, path: &Path) {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        let s = self.clone();
        launcher.launch(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            if let Err(e) = res {
                s.toast(&format!("{}: {e}", tr("Não foi possível abrir")));
            }
        });
    }

    fn show_in_folder(&self, path: &Path) {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        launcher.open_containing_folder(Some(&self.window), None::<&gio::Cancellable>, |_| {});
    }

    fn open_folder(&self) {
        let folder = self.settings.borrow().folder();
        let _ = std::fs::create_dir_all(&folder);
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&folder)));
        launcher.launch(Some(&self.window), None::<&gio::Cancellable>, |_| {});
    }

    fn rename(&self, path: &Path) {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let entry = gtk::Entry::builder().text(&stem).activates_default(true).build();
        let dialog = adw::AlertDialog::new(Some(tr("Renomear gravação")), None);
        dialog.set_extra_child(Some(&entry));
        dialog.add_response("cancel", tr("Cancelar"));
        dialog.add_response("rename", tr("Renomear"));
        dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("rename"));
        dialog.set_close_response("cancel");
        let s = self.clone();
        let path = path.to_path_buf();
        let field = entry.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "rename" {
                return;
            }
            let name = field.text().trim().to_string();
            if name.is_empty() || name.contains('/') {
                s.toast(tr("Nome inválido"));
                return;
            }
            let target = path.with_file_name(format!("{name}.{ext}"));
            if target.exists() {
                s.toast(tr("Já existe uma gravação com esse nome"));
                return;
            }
            match std::fs::rename(&path, &target) {
                Ok(()) => {
                    let meta = s.meta_cache.borrow_mut().remove(&path);
                    if let Some(m) = meta {
                        s.meta_cache.borrow_mut().insert(target, m);
                    }
                    s.refresh_library();
                }
                Err(e) => s.toast(&format!("{}: {e}", tr("Não foi possível renomear"))),
            }
        });
        dialog.present(Some(&self.window));
        entry.grab_focus();
    }

    fn trash(&self, path: &Path) {
        match gio::File::for_path(path).trash(None::<&gio::Cancellable>) {
            Ok(()) => {
                self.meta_cache.borrow_mut().remove(path);
                self.refresh_library();
                self.toast(tr("Movido para a lixeira"));
            }
            Err(e) => self.toast(&format!("{}: {e}", tr("Não foi possível apagar"))),
        }
    }

    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(text).timeout(4).build());
    }

    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("Fitavox")
            .application_icon("io.github.yvenscivel.Fitavox")
            .developer_name("Yvens Almeida")
            .version(env!("CARGO_PKG_VERSION"))
            .website("https://github.com/Yvenscivel/fitavox")
            .issue_url("https://github.com/Yvenscivel/fitavox/issues")
            .copyright("© 2026 Yvens Almeida")
            .license_type(gtk::License::MitX11)
            .comments(tr("Grave a tela, uma área, uma janela ou só o áudio do seu computador."))
            .build();
        about.present(Some(&self.window));
    }

    /// Activation from the dock or a second launch.
    pub fn activate(&self) {
        if self.phase.get() == Phase::Recording {
            self.show_controls();
        } else {
            self.window.present();
        }
    }

    /// Used by the UI self test: pretend to be in a phase.
    pub fn preview_phase(&self, page: &str) {
        match page {
            "live" => {
                self.set_phase(Phase::Recording);
                self.info.set_label(&format!("{} · PC + MIC · MP3", tr("SÓ ÁUDIO")));
                self.timecode.set_label("00:02:17");
                for i in 0..64 {
                    let v = ((i as f32 * 0.55).sin().abs() * 0.5 + 0.1) * (0.6 + (i % 5) as f32 * 0.1);
                    self.viz.push(v);
                }
            }
            "countdown" => {
                self.set_phase(Phase::Countdown);
                self.timecode.set_label("-00:00:03");
            }
            _ => {}
        }
    }

    /// UI self test: advance the fake recording by one frame (100 ms).
    pub fn demo_tick(&self, frame: u32) {
        let t = Duration::from_millis(137_000 + frame as u64 * 100);
        self.timecode.set_label(&timecode(t));
        let x = frame as f32;
        let v = ((x * 0.9).sin().abs() * 0.55 + (x * 0.37).cos().abs() * 0.3) * if frame % 7 == 0 { 0.4 } else { 1.0 };
        self.viz.push(v.min(1.0));
        // Turn the reels a fixed step per frame instead of by the clock.
        self.reels.set_running(false);
        self.reels.set_angle(frame as f64 * 0.42);
    }

    /// UI self test: show the settings dialog.
    pub fn demo_preferences(&self) {
        self.open_preferences();
    }

    /// UI self test: the dialog on screen, if any.
    pub fn visible_dialog(&self) -> Option<gtk::Widget> {
        self.window.visible_dialog().map(|d| d.upcast())
    }

    /// UI self test: open the area selector over a picture.
    pub fn demo_area(&self, background: gdk::Texture) {
        let app = self.app.clone();
        let initial = Some(crate::config::AreaFraction { x: 0.18, y: 0.2, w: 0.55, h: 0.5 });
        glib::spawn_future_local(async move {
            let _ = area::select_area(&app, None, initial, Some(background)).await;
        });
    }

    pub fn controls(&self) -> &ControlBar {
        &self.controls
    }
}
