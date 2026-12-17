mod config;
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

fn take_snapshot(s: &Studio, out: String) {
    let page = std::env::var("FITAVOX_SNAPSHOT_PAGE").unwrap_or_default();
    let target: gtk::Widget = if page == "controls" {
        s.controls().window.present();
        s.controls().update(Duration::from_secs(83), 0.4, false);
        s.controls().window.clone().upcast()
    } else {
        s.preview_phase(&page);
        s.window.clone().upcast()
    };
    let app = s.window.application();
    glib::timeout_add_local_once(Duration::from_millis(1800), move || {
        let paintable = gtk::WidgetPaintable::new(Some(&target));
        let (w, h) = (target.width(), target.height());
        let snap = gtk::Snapshot::new();
        paintable.snapshot(&snap, w as f64, h as f64);
        if let Some(node) = snap.to_node() {
            let renderer = gsk::CairoRenderer::new();
            if let Some(display) = gdk::Display::default()
                && renderer.realize_for_display(&display).is_ok()
            {
                let texture = renderer.render_texture(&node, None);
                let _ = texture.save_to_png(&out);
                renderer.unrealize();
                println!("snapshot {w}x{h} -> {out}");
            }
        }
        if let Some(app) = app {
            app.quit();
        }
    });
}
