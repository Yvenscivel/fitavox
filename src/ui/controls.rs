//! The small floating control pill shown while recording: time, level,
//! pause/resume, stop and hide.

use crate::i18n::tr;
use std::time::Duration;

use gtk::prelude::*;

use super::visualizer::Visualizer;
use crate::library::format_duration;

#[derive(Clone)]
pub struct ControlBar {
    pub window: gtk::Window,
    timer: gtk::Label,
    dot: gtk::Box,
    pause: gtk::Button,
    viz: Visualizer,
}

impl ControlBar {
    pub fn new(app: &adw::Application) -> Self {
        let window = gtk::Window::builder()
            .application(app)
            .title(tr("Fitavox — gravando"))
            .decorated(false)
            .resizable(false)
            .hide_on_close(true)
            .build();
        window.add_css_class("control-bar");

        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.add_css_class("live-dot");
        dot.set_valign(gtk::Align::Center);

        let timer = gtk::Label::new(Some("00:00"));
        timer.add_css_class("control-timer");
        timer.add_css_class("numeric");
        timer.set_width_chars(5);

        let viz = Visualizer::new(14, 74, 26);
        viz.area.set_valign(gtk::Align::Center);

        let pause = icon_button("media-playback-pause-symbolic", tr("Pausar"), "app.toggle-pause");
        let stop = icon_button("media-playback-stop-symbolic", tr("Parar e salvar"), "app.stop");
        stop.add_css_class("destructive-action");
        let hide = icon_button("view-conceal-symbolic", tr("Esconder"), "app.hide-controls");
        hide.add_css_class("flat");

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("control-surface");
        row.append(&dot);
        row.append(&timer);
        row.append(&viz.area);
        row.append(&pause);
        row.append(&stop);
        row.append(&hide);

        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&row));
        window.set_child(Some(&handle));

        Self { window, timer, dot, pause, viz }
    }

    pub fn update(&self, elapsed: Duration, level: f32, paused: bool) {
        self.timer.set_label(&format_duration(elapsed));
        if paused {
            self.dot.add_css_class("paused");
            self.pause.set_icon_name("media-playback-start-symbolic");
            self.pause.set_tooltip_text(Some(tr("Continuar")));
            self.viz.push(0.0);
        } else {
            self.dot.remove_css_class("paused");
            self.pause.set_icon_name("media-playback-pause-symbolic");
            self.pause.set_tooltip_text(Some(tr("Pausar")));
            self.viz.push(level);
        }
    }

    pub fn reset(&self) {
        self.timer.set_label("00:00");
        self.viz.clear();
    }
}

fn icon_button(icon: &str, tooltip: &str, action: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.set_tooltip_text(Some(tooltip));
    b.set_action_name(Some(action));
    b.set_valign(gtk::Align::Center);
    b.add_css_class("circular");
    b
}
