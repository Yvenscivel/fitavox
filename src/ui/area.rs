//! Full-screen, see-through overlay to drag the part of the screen to record.

use crate::i18n::tr;
use std::{cell::RefCell, rc::Rc};

use gtk::{gdk, glib, prelude::*};

use crate::config::AreaFraction;

#[derive(Clone, Copy, Default)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Default)]
struct State {
    rect: Option<Rect>,
    pending: Option<AreaFraction>,
    origin: (f64, f64),
    moving: Option<Rect>,
}

/// Returns the chosen area, or `None` if cancelled.
pub async fn select_area(
    app: &adw::Application,
    monitor: Option<gdk::Monitor>,
    initial: Option<AreaFraction>,
    background: Option<gdk::Texture>,
) -> Option<AreaFraction> {
    let (tx, rx) = async_channel::bounded::<Option<AreaFraction>>(1);

    let window = gtk::Window::builder()
        .application(app)
        .title(tr("Escolher área"))
        .decorated(false)
        .build();
    window.add_css_class("area-selector");

    let scale = monitor.as_ref().map(|m| m.scale()).unwrap_or(1.0);
    let state = Rc::new(RefCell::new(State { pending: initial, ..Default::default() }));

    let canvas = gtk::DrawingArea::new();
    canvas.set_hexpand(true);
    canvas.set_vexpand(true);
    canvas.set_cursor_from_name(Some("crosshair"));
    {
        let state = state.clone();
        canvas.set_draw_func(move |_, cr, w, h| {
            let (w, h) = (w as f64, h as f64);
            let mut st = state.borrow_mut();
            if let Some(p) = st.pending.take() {
                st.rect = Some(Rect { x: p.x * w, y: p.y * h, w: p.w * w, h: p.h * h });
            }
            cr.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
            cr.set_source_rgba(0.02, 0.02, 0.06, 0.55);
            cr.rectangle(0.0, 0.0, w, h);
            if let Some(r) = st.rect {
                cr.rectangle(r.x, r.y, r.w, r.h);
            }
            let _ = cr.fill();

            if let Some(r) = st.rect {
                cr.set_source_rgba(1.0, 0.353, 0.122, 1.0);
                cr.set_line_width(2.0);
                cr.rectangle(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
                let _ = cr.stroke();

                // corner handles
                cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
                for (cx, cy) in [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)] {
                    cr.arc(cx, cy, 5.0, 0.0, std::f64::consts::TAU);
                    let _ = cr.fill();
                }

                // size tag
                let text = format!(
                    "{} × {}",
                    (r.w * scale).round() as i64,
                    (r.h * scale).round() as i64
                );
                cr.select_font_face("Ubuntu Sans Mono", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
                cr.set_font_size(13.0);
                if let Ok(ext) = cr.text_extents(&text) {
                    let tw = ext.width() + 16.0;
                    let tx = r.x;
                    let ty = if r.y > 34.0 { r.y - 30.0 } else { r.y + r.h + 6.0 };
                    cr.set_source_rgba(1.0, 0.353, 0.122, 1.0);
                    cr.rectangle(tx, ty, tw, 24.0);
                    let _ = cr.fill();
                    cr.set_source_rgba(0.08, 0.08, 0.08, 1.0);
                    cr.move_to(tx + 8.0, ty + 16.5);
                    let _ = cr.show_text(&text);
                }
            }
        });
    }

    let drag = gtk::GestureDrag::new();
    {
        let state = state.clone();
        drag.connect_drag_begin(move |_, x, y| {
            let mut st = state.borrow_mut();
            st.origin = (x, y);
            st.moving = st.rect.filter(|r| r.contains(x, y));
        });
    }
    {
        let state = state.clone();
        let canvas = canvas.clone();
        drag.connect_drag_update(move |_, dx, dy| {
            let (w, h) = (canvas.width() as f64, canvas.height() as f64);
            let mut st = state.borrow_mut();
            let (ox, oy) = st.origin;
            if let Some(start) = st.moving {
                let x = (start.x + dx).clamp(0.0, w - start.w);
                let y = (start.y + dy).clamp(0.0, h - start.h);
                st.rect = Some(Rect { x, y, ..start });
            } else {
                let (x2, y2) = ((ox + dx).clamp(0.0, w), (oy + dy).clamp(0.0, h));
                st.rect = Some(Rect {
                    x: ox.min(x2),
                    y: oy.min(y2),
                    w: (x2 - ox).abs(),
                    h: (y2 - oy).abs(),
                });
            }
            drop(st);
            canvas.queue_draw();
        });
    }
    {
        let state = state.clone();
        let canvas = canvas.clone();
        drag.connect_drag_end(move |_, _, _| {
            let mut st = state.borrow_mut();
            if st.rect.is_some_and(|r| r.w < 16.0 || r.h < 16.0) {
                st.rect = None;
            }
            st.moving = None;
            drop(st);
            canvas.queue_draw();
        });
    }
    canvas.add_controller(drag);

    // toolbar
    let hint = gtk::Label::new(Some(tr("Arraste para escolher a área  ·  Enter grava  ·  Esc cancela")));
    let cancel = gtk::Button::with_label(tr("Cancelar"));
    cancel.add_css_class("flat");
    let full = gtk::Button::with_label(tr("Tela inteira"));
    let confirm = gtk::Button::with_label(tr("Gravar esta área"));
    confirm.add_css_class("suggested-action");
    for b in [&cancel, &full, &confirm] {
        b.add_css_class("pill");
    }
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.add_css_class("area-toolbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::Start);
    bar.append(&hint);
    bar.append(&cancel);
    bar.append(&full);
    bar.append(&confirm);

    // The frozen screen under the selection, so you see what you pick.
    let backdrop = gtk::Picture::new();
    backdrop.set_content_fit(gtk::ContentFit::Fill);
    backdrop.set_can_shrink(true);
    backdrop.set_hexpand(true);
    backdrop.set_vexpand(true);
    backdrop.add_css_class("area-backdrop");
    if let Some(t) = &background {
        backdrop.set_paintable(Some(t));
    }
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&backdrop));
    overlay.add_overlay(&canvas);
    overlay.add_overlay(&bar);
    window.set_child(Some(&overlay));

    let finish = {
        let window = window.clone();
        let tx = tx.clone();
        let state = state.clone();
        let canvas = canvas.clone();
        Rc::new(move |accept: bool| {
            let result = if accept {
                let (w, h) = (canvas.width() as f64, canvas.height() as f64);
                state.borrow().rect.map(|r| AreaFraction {
                    x: r.x / w,
                    y: r.y / h,
                    w: r.w / w,
                    h: r.h / h,
                })
            } else {
                None
            };
            let _ = tx.try_send(result);
            window.close();
        })
    };

    {
        let f = finish.clone();
        cancel.connect_clicked(move |_| f(false));
    }
    {
        let state = state.clone();
        let f = finish.clone();
        let canvas = canvas.clone();
        full.connect_clicked(move |_| {
            let (w, h) = (canvas.width() as f64, canvas.height() as f64);
            state.borrow_mut().rect = Some(Rect { x: 0.0, y: 0.0, w, h });
            f(true);
        });
    }
    {
        let f = finish.clone();
        let state = state.clone();
        confirm.connect_clicked(move |_| {
            if state.borrow().rect.is_some() {
                f(true);
            }
        });
    }

    let keys = gtk::EventControllerKey::new();
    {
        let f = finish.clone();
        let state = state.clone();
        keys.connect_key_pressed(move |_, key, _, _| match key {
            gdk::Key::Escape => {
                f(false);
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if state.borrow().rect.is_some() {
                    f(true);
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
    }
    window.add_controller(keys);
    {
        let tx = tx.clone();
        window.connect_close_request(move |_| {
            let _ = tx.try_send(None);
            glib::Propagation::Proceed
        });
    }

    match &monitor {
        Some(m) => window.fullscreen_on_monitor(m),
        None => window.fullscreen(),
    }
    window.present();

    rx.recv().await.ok().flatten()
}
