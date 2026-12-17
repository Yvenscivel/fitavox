//! The main window (dashboard) and the recording flow.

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

use super::{area, controls::ControlBar, prefs, visualizer::Visualizer};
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
    mode: Mode,
    monitor: Option<gdk::Monitor>,
}

#[derive(Clone)]
struct Tile {
    button: gtk::ToggleButton,
    state: gtk::Label,
}

struct RowWidgets {
    thumb: gtk::Picture,
    badge: gtk::Label,
    meta: gtk::Label,
    item: Item,
}

pub struct Inner {
    app: adw::Application,
    settings: Rc<RefCell<Settings>>,
    pub window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    hero: gtk::Stack,
    modes: Vec<(Mode, gtk::ToggleButton)>,
    sys_tile: Tile,
    mic_tile: Tile,
    cursor_tile: Tile,
    chips: gtk::Box,
    rec_button: gtk::Button,
    rec_sub: gtk::Label,
    rec_hint: gtk::Label,
    count_label: gtk::Label,
    count_caption: gtk::Label,
    live_pill: gtk::Label,
    live_dot: gtk::Box,
    big_timer: gtk::Label,
    live_caption: gtk::Label,
    live_pause: gtk::Button,
    live_viz: Visualizer,
    tab_videos: gtk::ToggleButton,
    tab_audios: gtk::ToggleButton,
    lib_stack: gtk::Stack,
    video_list: gtk::ListBox,
    audio_list: gtk::ListBox,
    controls: ControlBar,
    phase: Cell<Phase>,
    active: RefCell<Option<Active>>,
    countdown_cancelled: Cell<bool>,
    countdown_tick: Cell<bool>,
    meta_cache: RefCell<HashMap<PathBuf, Meta>>,
    rows: RefCell<HashMap<PathBuf, RowWidgets>>,
    folder_monitor: RefCell<Option<gio::FileMonitor>>,
    refresh_queued: Cell<bool>,
    ticker: RefCell<Option<glib::SourceId>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    controls_hide: RefCell<Option<glib::SourceId>>,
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

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    if !class.is_empty() {
        l.add_css_class(class);
    }
    l.set_xalign(0.0);
    l
}

fn mode_card(icon: &str, text: &str) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::new();
    b.add_css_class("mode-card");
    let v = gtk::Box::new(gtk::Orientation::Vertical, 8);
    v.set_valign(gtk::Align::Center);
    v.append(&gtk::Image::from_icon_name(icon));
    let l = gtk::Label::new(Some(text));
    v.append(&l);
    b.set_child(Some(&v));
    b
}

fn source_tile(icon: &str, name: &str) -> Tile {
    let button = gtk::ToggleButton::new();
    button.add_css_class("source-tile");
    let h = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    h.append(&gtk::Image::from_icon_name(icon));
    let v = gtk::Box::new(gtk::Orientation::Vertical, 1);
    v.append(&label(name, "tile-name"));
    let state = label("DESLIGADO", "tile-state");
    v.append(&state);
    h.append(&v);
    button.set_child(Some(&h));
    Tile { button, state }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Screen => "Tela inteira",
        Mode::Area => "Área da tela",
        Mode::Window => "Uma janela",
        Mode::AudioOnly => "Só áudio",
    }
}

impl Studio {
    pub fn new(app: &adw::Application) -> Self {
        let settings = Rc::new(RefCell::new(Settings::load()));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("YA Screen Recorder")
            .default_width(1000)
            .default_height(720)
            .width_request(820)
            .height_request(620)
            .build();
        window.add_css_class("main-window");

        // header
        let header = adw::HeaderBar::new();
        header.add_css_class("studio");
        let brand = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let logo = gtk::Image::from_icon_name("io.ya.ScreenRecorder");
        logo.set_pixel_size(26);
        brand.append(&logo);
        brand.append(&label("YA Screen Recorder", "brand-title"));
        let badge = gtk::Label::new(Some("STUDIO"));
        badge.add_css_class("brand-badge");
        badge.set_valign(gtk::Align::Center);
        brand.append(&badge);
        header.set_title_widget(Some(&brand));

        let menu = gio::Menu::new();
        menu.append(Some("Ajustes"), Some("app.preferences"));
        menu.append(Some("Abrir pasta das gravações"), Some("app.open-folder"));
        menu.append(Some("Sobre o YA Screen Recorder"), Some("app.about"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .tooltip_text("Menu")
            .build();
        let prefs_button = gtk::Button::from_icon_name("emblem-system-symbolic");
        prefs_button.set_tooltip_text(Some("Ajustes"));
        prefs_button.set_action_name(Some("app.preferences"));
        header.pack_end(&menu_button);
        header.pack_end(&prefs_button);

        // ---- hero: setup page
        let modes: Vec<(Mode, gtk::ToggleButton)> = vec![
            (Mode::Screen, mode_card("video-single-display-symbolic", "Tela inteira")),
            (Mode::Area, mode_card("ya-area-symbolic", "Área")),
            (Mode::Window, mode_card("focus-windows-symbolic", "Janela")),
            (Mode::AudioOnly, mode_card("audio-x-generic-symbolic", "Só áudio")),
        ];
        let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        mode_row.set_homogeneous(true);
        for (i, (_, b)) in modes.iter().enumerate() {
            if i > 0 {
                b.set_group(Some(&modes[0].1));
            }
            mode_row.append(b);
        }

        let sys_tile = source_tile("audio-speakers-symbolic", "Som do PC");
        let mic_tile = source_tile("audio-input-microphone-symbolic", "Microfone");
        let cursor_tile = source_tile("input-mouse-symbolic", "Cursor");
        let tiles = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        tiles.append(&sys_tile.button);
        tiles.append(&mic_tile.button);
        tiles.append(&cursor_tile.button);

        let chips = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let chips_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        chips_row.append(&chips);
        let adjust = gtk::Button::with_label("Ajustar");
        adjust.add_css_class("chip-button");
        adjust.set_action_name(Some("app.preferences"));
        chips_row.append(&adjust);

        let left = gtk::Box::new(gtk::Orientation::Vertical, 12);
        left.set_hexpand(true);
        left.append(&label("O QUE GRAVAR", "section-label"));
        left.append(&mode_row);
        let src_label = label("FONTES", "section-label");
        src_label.set_margin_top(6);
        left.append(&src_label);
        left.append(&tiles);
        chips_row.set_margin_top(6);
        left.append(&chips_row);

        let rec_button = gtk::Button::new();
        rec_button.add_css_class("rec-button");
        rec_button.set_tooltip_text(Some("Começar a gravar"));
        let rec_inner = gtk::Box::new(gtk::Orientation::Vertical, 2);
        rec_inner.set_valign(gtk::Align::Center);
        let rec_label = gtk::Label::new(Some("REC"));
        rec_label.add_css_class("rec-label");
        let rec_sub = gtk::Label::new(Some("Tela inteira"));
        rec_sub.add_css_class("rec-sub");
        rec_inner.append(&rec_label);
        rec_inner.append(&rec_sub);
        rec_button.set_child(Some(&rec_inner));
        let ring = gtk::Box::new(gtk::Orientation::Vertical, 0);
        ring.add_css_class("rec-ring");
        ring.set_halign(gtk::Align::Center);
        ring.append(&rec_button);
        let rec_hint = gtk::Label::new(Some("Ctrl + Shift + Alt + R"));
        rec_hint.add_css_class("hint");
        let right = gtk::Box::new(gtk::Orientation::Vertical, 12);
        right.set_valign(gtk::Align::Center);
        right.set_margin_start(12);
        right.set_margin_end(8);
        right.append(&ring);
        right.append(&rec_hint);

        let setup = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        setup.append(&left);
        setup.append(&right);

        // ---- hero: countdown page
        let count_label = gtk::Label::new(Some("3"));
        count_label.add_css_class("countdown-number");
        let count_caption = gtk::Label::new(Some(""));
        count_caption.add_css_class("countdown-caption");
        let count_cancel = gtk::Button::with_label("Cancelar");
        count_cancel.add_css_class("pill");
        count_cancel.set_halign(gtk::Align::Center);
        let countdown = gtk::Box::new(gtk::Orientation::Vertical, 8);
        countdown.set_valign(gtk::Align::Center);
        countdown.append(&count_label);
        countdown.append(&count_caption);
        countdown.append(&count_cancel);

        // ---- hero: live page
        let live_dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        live_dot.add_css_class("live-dot");
        live_dot.set_valign(gtk::Align::Center);
        let live_pill = gtk::Label::new(Some("GRAVANDO"));
        live_pill.add_css_class("live-pill");
        let pill_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        pill_row.append(&live_dot);
        pill_row.append(&live_pill);
        let big_timer = label("00:00", "big-timer");
        let live_caption = label("", "countdown-caption");
        let live_viz = Visualizer::new(56, 460, 64);
        live_viz.area.set_halign(gtk::Align::Start);
        let live_left = gtk::Box::new(gtk::Orientation::Vertical, 8);
        live_left.set_hexpand(true);
        live_left.set_valign(gtk::Align::Center);
        live_left.append(&pill_row);
        live_left.append(&big_timer);
        live_left.append(&live_caption);
        live_left.append(&live_viz.area);
        let live_pause = gtk::Button::from_icon_name("media-playback-pause-symbolic");
        live_pause.add_css_class("round-control");
        live_pause.set_tooltip_text(Some("Pausar"));
        live_pause.set_action_name(Some("app.toggle-pause"));
        let live_stop = gtk::Button::from_icon_name("media-playback-stop-symbolic");
        live_stop.add_css_class("round-control");
        live_stop.add_css_class("stop");
        live_stop.set_tooltip_text(Some("Parar e salvar"));
        live_stop.set_action_name(Some("app.stop"));
        let live_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        live_buttons.set_valign(gtk::Align::Center);
        live_buttons.append(&live_pause);
        live_buttons.append(&live_stop);
        let live = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        live.append(&live_left);
        live.append(&live_buttons);

        // ---- hero: saving page
        let spinner = adw::Spinner::new();
        spinner.set_size_request(48, 48);
        let saving = gtk::Box::new(gtk::Orientation::Vertical, 14);
        saving.set_valign(gtk::Align::Center);
        saving.append(&spinner);
        let saving_label = gtk::Label::new(Some("Salvando a gravação…"));
        saving_label.add_css_class("countdown-caption");
        saving.append(&saving_label);

        let hero = gtk::Stack::new();
        hero.set_transition_type(gtk::StackTransitionType::SlideUpDown);
        hero.set_transition_duration(380);
        hero.set_vhomogeneous(true);
        hero.add_named(&setup, Some("setup"));
        hero.add_named(&countdown, Some("countdown"));
        hero.add_named(&live, Some("live"));
        hero.add_named(&saving, Some("saving"));
        let hero_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        hero_card.add_css_class("studio-card");
        hero.set_margin_top(20);
        hero.set_margin_bottom(20);
        hero.set_margin_start(24);
        hero.set_margin_end(24);
        hero_card.append(&hero);

        // ---- library
        let tab_videos = gtk::ToggleButton::with_label("Vídeos");
        let tab_audios = gtk::ToggleButton::with_label("Áudios");
        tab_audios.set_group(Some(&tab_videos));
        tab_videos.set_active(true);
        let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        tabs.add_css_class("tab-switch");
        tabs.append(&tab_videos);
        tabs.append(&tab_audios);

        let lib_title = label("MINHAS GRAVAÇÕES", "section-label");
        lib_title.set_valign(gtk::Align::Center);
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let folder_btn = gtk::Button::from_icon_name("folder-open-symbolic");
        folder_btn.add_css_class("flat");
        folder_btn.set_tooltip_text(Some("Abrir pasta"));
        folder_btn.set_action_name(Some("app.open-folder"));
        let refresh_btn = gtk::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.add_css_class("flat");
        refresh_btn.set_tooltip_text(Some("Atualizar"));
        let lib_header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        lib_header.set_margin_top(16);
        lib_header.set_margin_start(20);
        lib_header.set_margin_end(14);
        lib_header.set_margin_bottom(8);
        lib_header.append(&lib_title);
        lib_header.append(&tabs);
        lib_header.append(&spacer);
        lib_header.append(&folder_btn);
        lib_header.append(&refresh_btn);

        let make_list = |icon: &str, text: &str| {
            let list = gtk::ListBox::new();
            list.add_css_class("library-list");
            list.set_selection_mode(gtk::SelectionMode::None);
            list.set_activate_on_single_click(false);
            let empty = gtk::Box::new(gtk::Orientation::Vertical, 10);
            empty.set_valign(gtk::Align::Center);
            empty.set_margin_top(36);
            empty.set_margin_bottom(36);
            let img = gtk::Image::from_icon_name(icon);
            img.add_css_class("empty-icon");
            empty.append(&img);
            let t = gtk::Label::new(Some(text));
            t.add_css_class("empty-title");
            empty.append(&t);
            let s = gtk::Label::new(Some("Aperte REC para fazer a primeira"));
            s.add_css_class("hint");
            empty.append(&s);
            list.set_placeholder(Some(&empty));
            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&list)
                .build();
            (list, scroll)
        };
        let (video_list, video_scroll) = make_list("camera-video-symbolic", "Nenhum vídeo ainda");
        let (audio_list, audio_scroll) = make_list("audio-x-generic-symbolic", "Nenhum áudio ainda");

        let lib_stack = gtk::Stack::new();
        lib_stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
        lib_stack.set_transition_duration(300);
        lib_stack.add_named(&video_scroll, Some("videos"));
        lib_stack.add_named(&audio_scroll, Some("audios"));
        lib_stack.set_margin_bottom(8);

        let lib_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        lib_card.add_css_class("studio-card");
        lib_card.set_vexpand(true);
        lib_card.append(&lib_header);
        lib_card.append(&lib_stack);

        let body = gtk::Box::new(gtk::Orientation::Vertical, 16);
        body.set_margin_start(22);
        body.set_margin_end(22);
        body.set_margin_bottom(22);
        body.set_margin_top(4);
        body.append(&hero_card);
        body.append(&lib_card);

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
            hero,
            modes,
            sys_tile,
            mic_tile,
            cursor_tile,
            chips,
            rec_button,
            rec_sub,
            rec_hint,
            count_label,
            count_caption,
            live_pill,
            live_dot,
            big_timer,
            live_caption,
            live_pause,
            live_viz,
            tab_videos,
            tab_audios,
            lib_stack,
            video_list,
            audio_list,
            controls,
            phase: Cell::new(Phase::Idle),
            active: RefCell::new(None),
            countdown_cancelled: Cell::new(false),
            countdown_tick: Cell::new(false),
            meta_cache: RefCell::new(HashMap::new()),
            rows: RefCell::new(HashMap::new()),
            folder_monitor: RefCell::new(None),
            refresh_queued: Cell::new(false),
            ticker: RefCell::new(None),
            hold: RefCell::new(None),
            controls_hide: RefCell::new(None),
        }));

        studio.load_settings_into_ui();
        studio.connect_signals(&count_cancel, &refresh_btn);
        studio.install_actions();
        studio.watch_folder();
        studio.refresh_library();
        studio
    }

    fn connect_signals(&self, count_cancel: &gtk::Button, refresh_btn: &gtk::Button) {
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
        for (tile, which) in [(&self.sys_tile, 0), (&self.mic_tile, 1), (&self.cursor_tile, 2)] {
            let s = self.clone();
            tile.button.connect_toggled(move |b| {
                {
                    let mut st = s.settings.borrow_mut();
                    match which {
                        0 => st.system_audio = b.is_active(),
                        1 => st.microphone = b.is_active(),
                        _ => st.show_cursor = b.is_active(),
                    }
                }
                s.settings_changed();
            });
        }
        {
            let s = self.clone();
            self.rec_button.connect_clicked(move |_| s.toggle_record());
        }
        {
            let s = self.clone();
            count_cancel.connect_clicked(move |_| s.countdown_cancelled.set(true));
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
        for list in [&self.video_list, &self.audio_list] {
            let s = self.clone();
            list.connect_row_activated(move |_, row| {
                let path = PathBuf::from(row.widget_name().as_str());
                s.play(&path);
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
                    s.show_controls(false);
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
                    s.show_controls(true);
                }
            }),
        );
        let s = self.clone();
        add("hide-controls", Box::new(move || s.controls.window.set_visible(false)));
        let s = self.clone();
        add("preferences", Box::new(move || s.open_preferences()));
        let s = self.clone();
        add("open-folder", Box::new(move || s.open_folder()));
        let s = self.clone();
        add("about", Box::new(move || s.show_about()));
    }

    // ---------------------------------------------------------- settings

    fn load_settings_into_ui(&self) {
        let st = self.settings.borrow().clone();
        for (mode, b) in &self.modes {
            b.set_active(*mode == st.mode);
        }
        self.sys_tile.button.set_active(st.system_audio);
        self.mic_tile.button.set_active(st.microphone);
        self.cursor_tile.button.set_active(st.show_cursor);
        self.update_setup_view();
    }

    fn settings_changed(&self) {
        self.settings.borrow().save();
        self.update_setup_view();
    }

    fn update_setup_view(&self) {
        let st = self.settings.borrow().clone();
        for tile in [&self.sys_tile, &self.mic_tile, &self.cursor_tile] {
            tile.state
                .set_label(if tile.button.is_active() { "LIGADO" } else { "DESLIGADO" });
        }
        self.cursor_tile.button.set_sensitive(st.mode.records_video());
        self.rec_sub.set_label(mode_name(st.mode));

        while let Some(child) = self.chips.first_child() {
            self.chips.remove(&child);
        }
        let mut chips: Vec<String> = Vec::new();
        if st.mode.records_video() {
            chips.push(st.video_format.label().into());
            chips.push(st.quality.short().into());
            chips.push(format!("{} fps", st.framerate));
        } else {
            chips.push(st.audio_format.label().into());
        }
        chips.push(if st.delay_seconds == 0 {
            "Sem contagem".into()
        } else {
            format!("Contagem de {} s", st.delay_seconds)
        });
        let folder = st.folder();
        chips.push(format!(
            "Salva em {}",
            folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        ));
        for c in chips {
            let l = gtk::Label::new(Some(&c));
            l.add_css_class("chip");
            self.chips.append(&l);
        }

        let no_audio = !st.system_audio && !st.microphone;
        let blocked = st.mode == Mode::AudioOnly && no_audio;
        self.rec_button.set_sensitive(!blocked);
        self.rec_hint.set_label(if blocked {
            "Ligue o som do PC ou o microfone"
        } else {
            "Ctrl + Shift + Alt + R"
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
        let page = match phase {
            Phase::Idle | Phase::Preparing => "setup",
            Phase::Countdown => "countdown",
            Phase::Recording => "live",
            Phase::Saving => "saving",
        };
        self.hero.set_visible_child_name(page);
        self.rec_button.set_sensitive(phase == Phase::Idle);
        if phase == Phase::Idle {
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
            self.toast("Ligue o som do PC ou o microfone para gravar só áudio");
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
                match area::select_area(&self.app, monitor.clone(), st.last_area).await {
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

        if st.delay_seconds > 0 && !self.countdown(st.delay_seconds, st.mode).await {
            if let Some(s) = stream {
                s.portal.close();
            }
            self.back_to_idle();
            return Ok(());
        }

        // The window must not end up in the video: hide it and give the
        // compositor a moment before the first frame is taken.
        if st.mode.records_video() {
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
                Some(VideoSource::PipeWire { fd: s.fd, node_id: s.node_id, crop }),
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

        self.active.replace(Some(Active { recorder, portal, mode: st.mode, monitor }));
        self.hold.replace(Some(self.app.hold()));
        self.live_caption.set_label(&match st.mode {
            Mode::AudioOnly => {
                let src = match (st.system_audio, st.microphone) {
                    (true, true) => "som do PC + microfone",
                    (true, false) => "som do PC",
                    _ => "microfone",
                };
                format!("Gravando só áudio · {src} · {}", st.audio_format.label())
            }
            m => format!("{} · {} · {}", mode_name(m), st.quality.short(), st.video_format.label()),
        });
        self.set_phase(Phase::Recording);
        self.controls.reset();
        self.live_viz.clear();
        self.start_ticker();

        // Floating control: shown when it can't end up in the video. On a
        // recorded screen it only appears on request (shortcut or dock).
        if matches!(st.mode, Mode::AudioOnly | Mode::Window) {
            self.show_controls(false);
        }
        Ok(())
    }

    async fn countdown(&self, seconds: u32, mode: Mode) -> bool {
        self.countdown_cancelled.set(false);
        self.count_caption.set_label(if mode.records_video() {
            "A janela some quando a gravação começar"
        } else {
            "Preparando a gravação de áudio"
        });
        self.set_phase(Phase::Countdown);
        for n in (1..=seconds).rev() {
            self.count_label.set_label(&n.to_string());
            let a = self.countdown_tick.get();
            self.countdown_tick.set(!a);
            self.count_label.remove_css_class(if a { "tick-a" } else { "tick-b" });
            self.count_label.add_css_class(if a { "tick-b" } else { "tick-a" });
            for _ in 0..10 {
                glib::timeout_future(Duration::from_millis(100)).await;
                if self.countdown_cancelled.get() {
                    return false;
                }
            }
        }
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
                    .title("Gravação salva")
                    .button_label("Abrir")
                    .timeout(6)
                    .build();
                let s = self.clone();
                toast.connect_button_clicked(move |_| s.play(&path));
                self.toasts.add_toast(toast);
            }
            RecEvent::Failed(err) => {
                self.refresh_library();
                self.toast(&format!("A gravação falhou: {err}"));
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
        self.big_timer.set_label(&library::format_duration(elapsed));
        self.controls.update(elapsed, level, paused);
        if paused {
            self.live_pill.set_label("PAUSADO");
            self.live_pill.add_css_class("paused");
            self.live_dot.add_css_class("paused");
            self.live_pause.set_icon_name("media-playback-start-symbolic");
            self.live_pause.set_tooltip_text(Some("Continuar"));
            self.live_viz.push(0.0);
        } else {
            self.live_pill.set_label("GRAVANDO");
            self.live_pill.remove_css_class("paused");
            self.live_dot.remove_css_class("paused");
            self.live_pause.set_icon_name("media-playback-pause-symbolic");
            self.live_pause.set_tooltip_text(Some("Pausar"));
            self.live_viz.push(level);
        }
    }

    /// Shows the floating control. With `peek`, on a screen that is being
    /// recorded it hides itself again after a few seconds.
    fn show_controls(&self, peek: bool) {
        if let Some(id) = self.controls_hide.take() {
            id.remove();
        }
        self.controls.window.present();
        if !peek {
            return;
        }
        let s = self.clone();
        let id = glib::timeout_add_local_once(Duration::from_millis(4000), move || {
            s.controls_hide.replace(None);
            if s.controls_on_recorded_screen() {
                s.controls.window.set_visible(false);
            }
        });
        self.controls_hide.replace(Some(id));
    }

    /// True if the floating control sits where the video can see it.
    fn controls_on_recorded_screen(&self) -> bool {
        let active = self.active.borrow();
        let Some(a) = active.as_ref() else { return false };
        match a.mode {
            Mode::AudioOnly | Mode::Window => false,
            Mode::Area => true,
            Mode::Screen => {
                let surface = self.controls.window.surface();
                let shown_on = surface.and_then(|surf| {
                    gdk::Display::default().and_then(|d| d.monitor_at_surface(&surf))
                });
                match (shown_on, &a.monitor) {
                    (Some(on), Some(rec)) => on.geometry() == rec.geometry(),
                    _ => true,
                }
            }
        }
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
            let row = self.build_row(&item, meta.as_ref());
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
        self.tab_videos.set_label(&format!("Vídeos  {nv}"));
        self.tab_audios.set_label(&format!("Áudios  {na}"));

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

    fn apply_meta(&self, path: &Path, meta: &Meta) {
        let rows = self.rows.borrow();
        let Some(r) = rows.get(path) else { return };
        if let Some(d) = meta.duration {
            r.badge.set_label(&library::format_duration(d));
            r.badge.set_visible(true);
        }
        r.meta.set_label(&library::format_size(r.item.size));
        if let Some(t) = &meta.thumbnail {
            r.thumb.set_filename(Some(t));
            r.thumb.set_visible(true);
        }
    }

    fn build_row(&self, item: &Item, meta: Option<&Meta>) -> gtk::ListBoxRow {
        let thumb = gtk::Picture::new();
        thumb.set_content_fit(gtk::ContentFit::Cover);
        thumb.set_size_request(128, 72);
        thumb.set_can_shrink(true);
        thumb.set_visible(false);
        let icon = gtk::Image::from_icon_name(match item.kind {
            Kind::Video => "camera-video-symbolic",
            Kind::Audio => "audio-x-generic-symbolic",
        });
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        let badge = gtk::Label::new(None);
        badge.add_css_class("duration-badge");
        badge.set_halign(gtk::Align::End);
        badge.set_valign(gtk::Align::End);
        badge.set_visible(false);

        let base = gtk::Box::new(gtk::Orientation::Vertical, 0);
        base.set_size_request(128, 72);
        base.append(&icon);
        icon.set_vexpand(true);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&base));
        overlay.add_overlay(&thumb);
        overlay.add_overlay(&badge);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("thumb-frame");
        if item.kind == Kind::Audio {
            frame.add_css_class("audio");
        }
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.set_valign(gtk::Align::Center);
        frame.append(&overlay);

        let title = label(&item.name, "row-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let sub = label(&library::format_date(item.modified), "row-sub");
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 4);
        texts.set_valign(gtk::Align::Center);
        texts.set_hexpand(true);
        texts.append(&title);
        texts.append(&sub);

        let meta_label = gtk::Label::new(Some(&library::format_size(item.size)));
        meta_label.add_css_class("row-meta");
        meta_label.set_valign(gtk::Align::Center);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        actions.add_css_class("row-actions");
        actions.set_valign(gtk::Align::Center);
        let mk = |icon: &str, tip: &str| {
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("flat");
            b.set_tooltip_text(Some(tip));
            actions.append(&b);
            b
        };
        let play = mk("media-playback-start-symbolic", "Reproduzir");
        let show = mk("folder-open-symbolic", "Mostrar na pasta");
        let rename = mk("document-edit-symbolic", "Renomear");
        let delete = mk("user-trash-symbolic", "Mover para a lixeira");
        delete.add_css_class("danger");

        let path = item.path.clone();
        {
            let s = self.clone();
            let p = path.clone();
            play.connect_clicked(move |_| s.play(&p));
        }
        {
            let s = self.clone();
            let p = path.clone();
            show.connect_clicked(move |_| s.show_in_folder(&p));
        }
        {
            let s = self.clone();
            let p = path.clone();
            rename.connect_clicked(move |_| s.rename(&p));
        }
        {
            let s = self.clone();
            let p = path.clone();
            delete.connect_clicked(move |_| s.trash(&p));
        }

        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        row_box.add_css_class("rec-row");
        row_box.append(&frame);
        row_box.append(&texts);
        row_box.append(&meta_label);
        row_box.append(&actions);

        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&row_box));
        row.set_widget_name(&path.to_string_lossy());

        let widgets = RowWidgets { thumb, badge, meta: meta_label, item: item.clone() };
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
                s.toast(&format!("Não foi possível abrir: {e}"));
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
        let dialog = adw::AlertDialog::new(Some("Renomear gravação"), None);
        dialog.set_extra_child(Some(&entry));
        dialog.add_response("cancel", "Cancelar");
        dialog.add_response("rename", "Renomear");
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
                s.toast("Nome inválido");
                return;
            }
            let target = path.with_file_name(format!("{name}.{ext}"));
            if target.exists() {
                s.toast("Já existe uma gravação com esse nome");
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
                Err(e) => s.toast(&format!("Não foi possível renomear: {e}")),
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
                self.toast("Movido para a lixeira");
            }
            Err(e) => self.toast(&format!("Não foi possível apagar: {e}")),
        }
    }

    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(text).timeout(4).build());
    }

    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("YA Screen Recorder")
            .application_icon("io.ya.ScreenRecorder")
            .developer_name("Yvens Almeida")
            .version(env!("CARGO_PKG_VERSION"))
            .website("https://github.com/Yvenscivel/ya-screen-recorder")
            .issue_url("https://github.com/Yvenscivel/ya-screen-recorder/issues")
            .copyright("© 2026 Yvens Almeida")
            .license_type(gtk::License::MitX11)
            .comments("Grave a tela, uma área, uma janela ou só o áudio do seu computador.")
            .build();
        about.present(Some(&self.window));
    }

    /// Activation from the dock or a second launch.
    pub fn activate(&self) {
        if self.phase.get() == Phase::Recording {
            self.show_controls(true);
        } else {
            self.window.present();
        }
    }

    /// Used by the UI self test: pretend to be in a phase.
    pub fn preview_phase(&self, page: &str) {
        match page {
            "live" => {
                self.live_caption.set_label("Gravando só áudio · som do PC + microfone · MP3");
                self.big_timer.set_label("02:17");
                for i in 0..56 {
                    let v = ((i as f32 * 0.55).sin().abs() * 0.5 + 0.1) * (0.6 + (i % 5) as f32 * 0.1);
                    self.live_viz.push(v);
                }
                self.hero.set_transition_duration(0);
                self.hero.set_visible_child_name("live");
            }
            "countdown" => {
                self.count_caption.set_label("A janela some quando a gravação começar");
                self.hero.set_transition_duration(0);
                self.hero.set_visible_child_name("countdown");
            }
            _ => {}
        }
    }

    pub fn controls(&self) -> &ControlBar {
        &self.controls
    }
}
