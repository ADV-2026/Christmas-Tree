//! [`tree_core::Canvas`] implemented on top of the egui painter.

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, Stroke, pos2, vec2};
use tree_core::{Area, Canvas, Rgba, V2};

pub struct EguiCanvas<'a> {
    pub painter: &'a egui::Painter,
}

fn col(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn pos(p: V2) -> Pos2 {
    pos2(p.x, p.y)
}

fn rect(a: Area) -> Rect {
    Rect::from_min_size(pos2(a.x, a.y), vec2(a.w, a.h))
}

/// Convert an egui rect into a core [`Area`].
pub fn area(r: Rect) -> Area {
    Area {
        x: r.left(),
        y: r.top(),
        w: r.width(),
        h: r.height(),
    }
}

impl Canvas for EguiCanvas<'_> {
    fn line(&mut self, a: V2, b: V2, width: f32, color: Rgba) {
        self.painter
            .line_segment([pos(a), pos(b)], Stroke::new(width, col(color)));
    }

    fn circle(&mut self, center: V2, radius: f32, color: Rgba) {
        self.painter.circle_filled(pos(center), radius, col(color));
    }

    fn ellipse(&mut self, center: V2, rx: f32, ry: f32, color: Rgba) {
        self.painter
            .add(Shape::ellipse_filled(pos(center), vec2(rx, ry), col(color)));
    }

    fn polygon(&mut self, points: &[V2], color: Rgba) {
        self.painter.add(Shape::convex_polygon(
            points.iter().map(|&p| pos(p)).collect(),
            col(color),
            Stroke::NONE,
        ));
    }

    fn rect(&mut self, a: Area, color: Rgba) {
        self.painter.rect_filled(rect(a), 0.0, col(color));
    }

    fn vertical_gradient(&mut self, a: Area, top: Rgba, bottom: Rgba) {
        let r = rect(a);
        let mut mesh = Mesh::default();
        mesh.colored_vertex(r.left_top(), col(top));
        mesh.colored_vertex(r.right_top(), col(top));
        mesh.colored_vertex(r.right_bottom(), col(bottom));
        mesh.colored_vertex(r.left_bottom(), col(bottom));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        self.painter.add(Shape::mesh(mesh));
    }
}
