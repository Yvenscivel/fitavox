//! Hand-drawn parts of the "tape deck" look: spinning reels and the
//! barcode mark next to the name.

use std::{
    cell::{Cell, RefCell},
    f64::consts::{PI, TAU},
    rc::Rc,
};

use gtk::{glib, prelude::*};

const ORANGE: (f64, f64, f64) = (1.0, 0.353, 0.122);

#[derive(Clone)]
pub struct Reels {
    pub area: gtk::DrawingArea,
    angle: Rc<Cell<f64>>,
    running: Rc<Cell<bool>>,
    tick: Rc<RefCell<Option<gtk::TickCallbackId>>>,
    last_frame: Rc<Cell<i64>>,
}

impl Reels {
    pub fn new(width: i32, height: i32) -> Self {
        let area = gtk::DrawingArea::new();
        area.add_css_class("reels");
        area.set_content_width(width);
        area.set_content_height(height);
        let angle = Rc::new(Cell::new(0.0f64));
        let running = Rc::new(Cell::new(false));

        let a = angle.clone();
        let run = running.clone();
        area.set_draw_func(move |widget, cr, w, h| {
            let fg = widget.color();
            let (fr, fg_, fb) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);
            let (w, h) = (w as f64, h as f64);
            let r = (h / 2.0 - 2.0).min(w / 4.4);
            let cy = h / 2.0;
            let left = (r + 2.0, 0.78);
            let right = (w - r - 2.0, 0.50);
            let angle = a.get();

            // tape running between the two packs
            let ly = cy + r * left.1;
            let ry = cy + r * right.1;
            cr.set_source_rgba(fr, fg_, fb, 0.35);
            cr.set_line_width(1.5);
            cr.move_to(left.0, ly);
            cr.line_to(w / 2.0, h - 3.0);
            cr.line_to(right.0, ry);
            let _ = cr.stroke();
            // head
            cr.set_source_rgba(ORANGE.0, ORANGE.1, ORANGE.2, if run.get() { 1.0 } else { 0.5 });
            cr.rectangle(w / 2.0 - 5.0, h - 6.0, 10.0, 4.0);
            let _ = cr.fill();

            for (i, (cx, pack)) in [left, right].into_iter().enumerate() {
                // outer flange
                cr.set_source_rgba(fr, fg_, fb, 0.22);
                cr.set_line_width(1.5);
                cr.arc(cx, cy, r, 0.0, TAU);
                let _ = cr.stroke();
                // tape pack
                cr.set_source_rgba(fr, fg_, fb, 0.10);
                cr.arc(cx, cy, r * pack, 0.0, TAU);
                let _ = cr.fill();
                cr.set_source_rgba(fr, fg_, fb, 0.30);
                cr.set_line_width(1.0);
                cr.arc(cx, cy, r * pack, 0.0, TAU);
                let _ = cr.stroke();
                // hub with three spokes
                let rot = angle * if i == 0 { 0.64 } else { 1.0 };
                cr.set_source_rgba(ORANGE.0, ORANGE.1, ORANGE.2, 1.0);
                cr.arc(cx, cy, r * 0.30, 0.0, TAU);
                let _ = cr.fill();
                cr.set_source_rgba(0.04, 0.04, 0.04, 1.0);
                cr.arc(cx, cy, r * 0.09, 0.0, TAU);
                let _ = cr.fill();
                cr.set_line_width((r * 0.07).max(1.5));
                for k in 0..3 {
                    let t = rot + k as f64 * TAU / 3.0;
                    cr.move_to(cx + t.cos() * r * 0.12, cy + t.sin() * r * 0.12);
                    cr.line_to(cx + t.cos() * r * 0.28, cy + t.sin() * r * 0.28);
                }
                let _ = cr.stroke();
            }
        });

        Self {
            area,
            angle,
            running,
            tick: Rc::new(RefCell::new(None)),
            last_frame: Rc::new(Cell::new(0)),
        }
    }

    /// Sets the reel angle by hand (used to render animation frames).
    pub fn set_angle(&self, angle: f64) {
        self.angle.set(angle);
        self.area.queue_draw();
    }

    pub fn set_running(&self, running: bool) {
        if self.running.replace(running) == running {
            return;
        }
        if running {
            self.last_frame.set(0);
            let angle = self.angle.clone();
            let last = self.last_frame.clone();
            let id = self.area.add_tick_callback(move |area, clock| {
                let now = clock.frame_time();
                let prev = last.replace(now);
                if prev != 0 {
                    let dt = (now - prev) as f64 / 1_000_000.0;
                    angle.set((angle.get() + dt * PI * 1.4) % (TAU * 100.0));
                }
                area.queue_draw();
                glib::ControlFlow::Continue
            });
            self.tick.replace(Some(id));
        } else if let Some(id) = self.tick.take() {
            id.remove();
            self.area.queue_draw();
        }
    }
}

/// The small orange barcode next to the name. Bars are fixed, from the
/// letters of the name, so it never changes.
pub fn barcode(width: i32, height: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(width);
    area.set_content_height(height);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(|_, cr, w, h| {
        let pattern: Vec<u8> = "FITAVOXRECORDER".bytes().collect();
        let mut x = 0.0;
        let mut i = 0usize;
        cr.set_source_rgba(ORANGE.0, ORANGE.1, ORANGE.2, 1.0);
        while x < w as f64 {
            let b = pattern[i % pattern.len()];
            let bar = 1.0 + (b % 3) as f64;
            let gap = 1.0 + ((b / 3) % 3) as f64;
            cr.rectangle(x, 0.0, bar, h as f64);
            x += bar + gap;
            i += 1;
        }
        let _ = cr.fill();
    });
    area
}
