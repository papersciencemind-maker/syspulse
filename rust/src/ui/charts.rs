//! Rounded Cairo LineChart (with gradient fill & dashed grid) and MemoryBar widgets.

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

use cairo::{Context, LineCap, LineJoin, LinearGradient};
use gtk::prelude::*;

fn hex_to_rgb(hex: &str) -> (f64, f64, f64) {
    let s = hex.trim_start_matches('#');
    if s.len() != 6 {
        return (0.11, 0.55, 0.97);
    }
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(29) as f64 / 255.0;
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(140) as f64 / 255.0;
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(248) as f64 / 255.0;
    (r, g, b)
}

fn is_dark(widget: &gtk::DrawingArea) -> bool {
    let fg = widget.style_context().color(gtk::StateFlags::NORMAL);
    (0.299 * fg.red() + 0.587 * fg.green() + 0.114 * fg.blue()) > 0.5
}

fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let rad = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - rad, y + rad, rad, -PI / 2.0, 0.0);
    cr.arc(x + w - rad, y + h - rad, rad, 0.0, PI / 2.0);
    cr.arc(x + rad, y + h - rad, rad, PI / 2.0, PI);
    cr.arc(x + rad, y + rad, rad, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

#[derive(Clone)]
pub struct LineChart {
    pub widget: gtk::DrawingArea,
    data: Rc<RefCell<(Vec<f64>, String)>>,
}

impl LineChart {
    pub fn new(
        color_hex: &str,
        label: &str,
        show_grid: bool,
        min_height: i32,
        compact: bool,
        show_scale: bool,
    ) -> Self {
        let rgb = hex_to_rgb(color_hex);
        let data = Rc::new(RefCell::new((Vec::<f64>::new(), label.to_string())));
        let area = gtk::DrawingArea::new();
        area.set_size_request(if compact { 64 } else { -1 }, min_height);
        area.set_hexpand(!compact);
        area.set_vexpand(!compact);

        let d2 = Rc::clone(&data);
        area.connect_draw(move |widget, cr| {
            let alloc = widget.allocation();
            let w = alloc.width() as f64;
            let h = alloc.height() as f64;
            if w < 10.0 || h < 10.0 {
                return glib::Propagation::Proceed;
            }
            let dark = is_dark(widget);
            let (r, g, b) = rgb;
            let radius = if compact { 4.0 } else { 8.0 };

            let _ = cr.save();
            rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, radius);
            cr.clip();

            if dark {
                cr.set_source_rgba(0.11, 0.12, 0.14, 0.92);
            } else {
                cr.set_source_rgba(0.99, 0.995, 1.0, 1.0);
            }
            cr.rectangle(0.0, 0.0, w, h);
            let _ = cr.fill();

            if show_grid {
                cr.set_line_width(1.0);
                cr.set_dash(&[3.0, 3.0], 0.0);
                if dark {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                } else {
                    cr.set_source_rgba(0.0, 0.0, 0.0, 0.06);
                }
                for i in 1..4 {
                    let y = (h * (i as f64 / 4.0)).round() + 0.5;
                    cr.move_to(0.0, y);
                    cr.line_to(w, y);
                }
                for j in 1..6 {
                    let x = (w * (j as f64 / 6.0)).round() + 0.5;
                    cr.move_to(x, 0.0);
                    cr.line_to(x, h);
                }
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
            }

            let borrowed = d2.borrow();
            let vals = &borrowed.0;
            if vals.len() >= 2 {
                let pad_top = if compact { 2.5 } else { 4.0 };
                let pad_bot = 1.5;
                let usable_h = (h - pad_top - pad_bot).max(1.0);
                let step_x = w / (vals.len() - 1) as f64;
                let pts: Vec<(f64, f64)> = vals
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let clamped = v.clamp(0.0, 100.0);
                        (i as f64 * step_x, pad_top + (1.0 - clamped / 100.0) * usable_h)
                    })
                    .collect();

                let grad = LinearGradient::new(0.0, pad_top, 0.0, h);
                grad.add_color_stop_rgba(0.0, r, g, b, if compact { 0.28 } else { 0.30 });
                grad.add_color_stop_rgba(1.0, r, g, b, 0.04);

                cr.move_to(0.0, h);
                for (x, y) in &pts {
                    cr.line_to(*x, *y);
                }
                cr.line_to(w, h);
                cr.close_path();
                let _ = cr.set_source(&grad);
                let _ = cr.fill();

                cr.move_to(pts[0].0, pts[0].1);
                for (x, y) in pts.iter().skip(1) {
                    cr.line_to(*x, *y);
                }
                cr.set_source_rgba(r, g, b, 0.96);
                cr.set_line_width(if compact { 1.25 } else { 1.9 });
                cr.set_line_join(LineJoin::Round);
                cr.set_line_cap(LineCap::Round);
                let _ = cr.stroke();
            }

            if !borrowed.1.is_empty() {
                cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                cr.set_font_size(if compact { 9.5 } else { 10.5 });
                if dark {
                    cr.set_source_rgba(0.92, 0.94, 0.97, 0.80);
                } else {
                    cr.set_source_rgba(0.18, 0.20, 0.25, 0.78);
                }
                cr.move_to(7.0, 14.0);
                let _ = cr.show_text(&borrowed.1);
            }

            if show_scale && !compact && w >= 160.0 && h >= 70.0 {
                cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                cr.set_font_size(9.5);
                if dark {
                    cr.set_source_rgba(0.9, 0.92, 0.95, 0.45);
                } else {
                    cr.set_source_rgba(0.2, 0.22, 0.28, 0.42);
                }
                cr.move_to(w - 36.0, 13.0);
                let _ = cr.show_text("100%");
                cr.move_to(w - 30.0, h * 0.5 - 3.0);
                let _ = cr.show_text("50%");
            }

            let _ = cr.restore();

            rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, radius);
            cr.set_source_rgba(r, g, b, if compact { 0.55 } else { 0.42 });
            cr.set_line_width(1.0);
            let _ = cr.stroke();

            glib::Propagation::Proceed
        });

        Self { widget: area, data }
    }

    pub fn set_data(&self, values: &[f64], label: Option<&str>) {
        let mut d = self.data.borrow_mut();
        let changed = d.0.as_slice() != values || label.is_some_and(|l| l != d.1);
        if !changed {
            return;
        }
        d.0.clear();
        d.0.extend_from_slice(values);
        if let Some(l) = label {
            d.1.clear();
            d.1.push_str(l);
        }
        drop(d);
        if self.widget.is_mapped() {
            self.widget.queue_draw();
        }
    }
}

#[derive(Clone)]
pub struct MemoryBar {
    pub widget: gtk::DrawingArea,
    vals: Rc<RefCell<(f64, f64, f64)>>,
}

impl MemoryBar {
    pub fn new(color_used: &str, color_cached: &str) -> Self {
        let rgb_u = hex_to_rgb(color_used);
        let rgb_c = hex_to_rgb(color_cached);
        let vals: Rc<RefCell<(f64, f64, f64)>> = Rc::new(RefCell::new((0.0, 0.0, 1.0)));
        let area = gtk::DrawingArea::new();
        area.set_size_request(-1, 18);
        area.set_hexpand(true);

        let v2 = Rc::clone(&vals);
        area.connect_draw(move |widget, cr| {
            let alloc = widget.allocation();
            let w = alloc.width() as f64;
            let h = alloc.height() as f64;
            let dark = is_dark(widget);
            let (used, cached, total) = *v2.borrow();
            let total = total.max(1.0);

            let _ = cr.save();
            rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 6.0);
            cr.clip();

            if dark {
                cr.set_source_rgba(0.16, 0.17, 0.20, 1.0);
            } else {
                cr.set_source_rgba(0.91, 0.92, 0.95, 1.0);
            }
            cr.rectangle(0.0, 0.0, w, h);
            let _ = cr.fill();

            let uw = ((used / total) * w).min(w);
            let cw = ((cached / total) * w).min((w - uw).max(0.0));
            cr.set_source_rgba(rgb_u.0, rgb_u.1, rgb_u.2, 0.92);
            cr.rectangle(0.0, 0.0, uw, h);
            let _ = cr.fill();

            cr.set_source_rgba(rgb_c.0, rgb_c.1, rgb_c.2, 0.65);
            cr.rectangle(uw, 0.0, cw, h);
            let _ = cr.fill();
            let _ = cr.restore();

            rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 6.0);
            cr.set_source_rgba(rgb_u.0, rgb_u.1, rgb_u.2, 0.45);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
            glib::Propagation::Proceed
        });

        Self { widget: area, vals }
    }

    pub fn set_values(&self, used: f64, cached: f64, total: f64) {
        *self.vals.borrow_mut() = (used.max(0.0), cached.max(0.0), total.max(1.0));
        if self.widget.is_mapped() {
            self.widget.queue_draw();
        }
    }
}
