mod config;
mod i18n;
mod library;
mod portal;
mod recorder;
mod selftest;
mod ui;

use std::{cell::RefCell, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{gdk, gio, glib, gsk};

use ui::studio::Studio;

pub const APP_ID: &str = "io.github.yvenscivel.Fitavox";

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = selftest::run(&args) {
        std::process::exit(code);
    }
    // Language first: it also sets LANGUAGE for GTK and libadwaita.
    i18n::init(config::Settings::load().language.as_deref());
    gst::init().expect("GStreamer could not start");

    // FITAVOX_SNAPSHOT=out.png [FITAVOX_SNAPSHOT_PAGE=live|countdown|controls] renders
    // the window to a PNG and quits (used to check the layout).
    let snapshot = std::env::var("FITAVOX_SNAPSHOT").ok();
    let mut flags = gio::ApplicationFlags::empty();
    if snapshot.is_some() {
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();

    let studio: Rc<RefCell<Option<Studio>>> = Rc::new(RefCell::new(None));
    {
        let studio = studio.clone();
        app.connect_startup(move |app| {
            adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
            let provider = gtk::CssProvider::new();
            provider.load_from_string(include_str!("../data/style.css"));
            if let Some(display) = gdk::Display::default() {
                gtk::style_context_add_provider_for_display(
                    &display,
                    &provider,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
                // Icons in development runs, before they are installed.
                let theme = gtk::IconTheme::for_display(&display);
                theme.add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/data/icons"));
            }
            gtk::Window::set_default_icon_name(APP_ID);
            if std::env::var_os("FITAVOX_SNAPSHOT").is_some()
                && let Some(gs) = gtk::Settings::default()
            {
                // Screenshots: no opening animations half way through.
                gs.set_gtk_enable_animations(false);
            }
            app.set_accels_for_action("app.preferences", &["<Ctrl>comma"]);
            // Built here so the actions exist even when the app is started
            // by a shortcut (D-Bus activation) without being activated.
            studio.replace(Some(Studio::new(app)));
        });
    }
    {
        let studio = studio.clone();
        let first = std::cell::Cell::new(true);
        app.connect_activate(move |_| {
            let Some(s) = studio.borrow().clone() else { return };
            if first.replace(false)
                && let Some(out) = snapshot.clone()
            {
                s.window.present();
                take_snapshot(&s, out);
                return;
            }
            s.activate();
        });
    }
    app.run_with_args(&args[..1])
}

fn render(target: &gtk::Widget, out: &str) -> bool {
    let paintable = gtk::WidgetPaintable::new(Some(target));
    let (w, h) = (target.width(), target.height());
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w as f64, h as f64);
    if let Some(node) = snap.to_node() {
        let renderer = gsk::CairoRenderer::new();
        if let Some(display) = gdk::Display::default()
            && renderer.realize_for_display(&display).is_ok()
        {
            let texture = renderer.render_texture(&node, None);
            let _ = texture.save_to_png(out);
            renderer.unrealize();
            println!("snapshot {w}x{h} -> {out}");
            return true;
        }
        eprintln!("snapshot: renderer failed");
    }
    false
}

/// FITAVOX_SNAPSHOT_PAGE: (empty) | live | countdown | controls | prefs |
/// area (needs FITAVOX_SNAPSHOT_BG=image) | live-gif (writes OUT-NN.png,
/// FITAVOX_SNAPSHOT_FRAMES frames 100 ms apart).
fn take_snapshot(s: &Studio, out: String) {
    let page = std::env::var("FITAVOX_SNAPSHOT_PAGE").unwrap_or_default();
    let app = s.window.application();
    let main: gtk::Widget = s.window.clone().upcast();
    let target = Rc::new(RefCell::new(main));
    match page.as_str() {
        "controls" => {
            s.controls().window.present();
            for i in 0..14 {
                s.controls().update(Duration::from_secs(83), 0.25 + (i % 4) as f32 * 0.15, false);
            }
            target.replace(s.controls().window.clone().upcast());
        }
        "prefs" => {
            // After the window is on screen, or the dialog opens on its own.
            let s = s.clone();
            glib::timeout_add_local_once(Duration::from_millis(700), move || s.demo_preferences());
        }
        "area" => {
            let bg = std::env::var("FITAVOX_SNAPSHOT_BG").ok().and_then(|p| gdk::Texture::from_filename(p).ok());
            if let Some(bg) = bg {
                s.demo_area(bg);
            }
        }
        "live-gif" => s.preview_phase("live"),
        other => s.preview_phase(other),
    }

    if page == "live-gif" {
        let frames: u32 = std::env::var("FITAVOX_SNAPSHOT_FRAMES").ok().and_then(|f| f.parse().ok()).unwrap_or(30);
        let s = s.clone();
        let n = std::cell::Cell::new(0u32);
        glib::timeout_add_local_once(Duration::from_millis(2500), move || {
            glib::timeout_add_local(Duration::from_millis(40), move || {
                let i = n.get();
                // A widget waiting for layout draws nothing: keep trying until
                // this frame is drawn, then change the picture for the next.
                if !render(&target.borrow(), &format!("{out}-{i:02}.png")) {
                    return glib::ControlFlow::Continue;
                }
                s.demo_tick(i);
                n.set(i + 1);
                if i + 1 >= frames {
                    if let Some(app) = s.window.application() {
                        app.quit();
                    }
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
        });
        return;
    }

    let s2 = s.clone();
    let tries = std::cell::Cell::new(0u32);
    glib::timeout_add_local_once(Duration::from_millis(1800), move || {
        // Retry until the target has been laid out and draws something.
        glib::timeout_add_local(Duration::from_millis(200), move || {
            if page == "area"
                && let Some(app) = &app
                && let Some(w) = app.windows().into_iter().find(|w| w.has_css_class("area-selector"))
            {
                target.replace(w.upcast());
            }
            if page == "prefs"
                && let Some(d) = s2.visible_dialog()
            {
                target.replace(d);
            }
            tries.set(tries.get() + 1);
            let done = render(&target.borrow(), &out);
            if !done && tries.get() < 60 {
                return glib::ControlFlow::Continue;
            }
            if !done {
                eprintln!("snapshot: nothing to draw for {out}");
            }
            if let Some(app) = &app {
                app.quit();
            }
            glib::ControlFlow::Break
        });
    });
}
