//! Animated audio level bars.

use std::{cell::RefCell, collections::VecDeque, f64::consts::PI, rc::Rc};

use gtk::prelude::*;

#[derive(Clone)]
pub struct Visualizer {
    pub area: gtk::DrawingArea,
    levels: Rc<RefCell<VecDeque<f32>>>,
}

impl Visualizer {
    pub fn new(bars: usize, width: i32, height: i32) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_content_width(width);
        area.set_content_height(height);
        let levels = Rc::new(RefCell::new(VecDeque::from(vec![0.0f32; bars])));

        let lv = levels.clone();
        area.set_draw_func(move |_, cr, w, h| {
            let levels = lv.borrow();
            let n = levels.len().max(1) as f64;
            let (w, h) = (w as f64, h as f64);
            let slot = w / n;
            let bar = (slot * 0.58).max(2.0);
            let radius = bar / 2.0;
            for (i, level) in levels.iter().enumerate() {
                let t = i as f64 / (n - 1.0).max(1.0);
                // violet -> pink across the bars
                let (r, g, b) = (
                    0.49 + (1.0 - 0.49) * t,
                    0.36 + (0.23 - 0.36) * t,
                    1.0 + (0.36 - 1.0) * t,
                );
                let v = (*level as f64).sqrt().clamp(0.0, 1.0);
                let bh = (v * (h - 2.0)).max(bar.min(4.0));
                let x = i as f64 * slot + (slot - bar) / 2.0;
                let y = (h - bh) / 2.0;
                cr.set_source_rgba(r, g, b, 0.35 + 0.65 * v.max(0.15));
                rounded_rect(cr, x, y, bar, bh, radius);
                let _ = cr.fill();
            }
        });
        Self { area, levels }
    }

    /// Adds the newest level on the right, shifting the others left.
    pub fn push(&self, level: f32) {
        {
            let mut levels = self.levels.borrow_mut();
            let last = levels.back().copied().unwrap_or(0.0);
            // fast attack, softer release
            let v = if level >= last { level } else { last * 0.55 + level * 0.45 };
            levels.pop_front();
            levels.push_back(v);
        }
        self.area.queue_draw();
    }

    pub fn clear(&self) {
        for v in self.levels.borrow_mut().iter_mut() {
            *v = 0.0;
        }
        self.area.queue_draw();
    }
}

fn rounded_rect(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}
