//! Crisp monochrome vector icons painted directly with egui::Painter (zero OS emojis).
use eframe::egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Brand,
    Play,
    Pause,
    Stop,
    Step,
    Select,
    Move,
    Rotate,
    Scale,
    Mesh3D,
    Light,
    Camera,
    Rect2D,
    Circle2D,
    Text,
    Particles,
    Audio,
    Node,
    Eye,
    EyeOff,
    Trash,
    Duplicate,
    Undo,
    Redo,
    Plus,
    Agent,
    Export,
    Shot,
    Save,
    Grid,
    Search,
    Terrain,
    Brush,
    Airbrush,
    Pixel,
    Eraser,
    Fill,
    Eyedropper,
    Line,
    Layers,
    Sculpt,
    Subdivide,
    Extrude,
    Mirror,
    Import,
}

pub fn paint(p: &Painter, c: Pos2, size: f32, icon: Icon, col: Color32) {
    let s = size * 0.5;
    let st = Stroke::new(1.4, col);
    let thin = Stroke::new(1.15, col);
    match icon {
        Icon::Brand => {
            // Minimalist geometric 6-axis ice crystal
            for k in 0..3 {
                let a = (k as f32) * std::f32::consts::FRAC_PI_3;
                let dx = a.cos() * s * 0.92;
                let dy = a.sin() * s * 0.92;
                p.line_segment([pos2(c.x - dx, c.y - dy), pos2(c.x + dx, c.y + dy)], st);
            }
            p.circle_stroke(c, s * 0.38, thin);
        }
        Icon::Play => {
            let pts = vec![
                pos2(c.x - s * 0.45, c.y - s * 0.65),
                pos2(c.x + s * 0.68, c.y),
                pos2(c.x - s * 0.45, c.y + s * 0.65),
            ];
            p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        Icon::Pause => {
            let w = s * 0.34;
            let h = s * 1.25;
            p.rect_filled(Rect::from_center_size(pos2(c.x - s * 0.35, c.y), vec2(w, h)), 1.5, col);
            p.rect_filled(Rect::from_center_size(pos2(c.x + s * 0.35, c.y), vec2(w, h)), 1.5, col);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(s * 1.15, s * 1.15)), 2.0, col);
        }
        Icon::Step => {
            let pts = vec![
                pos2(c.x - s * 0.55, c.y - s * 0.55),
                pos2(c.x + s * 0.25, c.y),
                pos2(c.x - s * 0.55, c.y + s * 0.55),
            ];
            p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
            p.rect_filled(Rect::from_center_size(pos2(c.x + s * 0.5, c.y), vec2(s * 0.24, s * 1.1)), 1.0, col);
        }
        Icon::Select => {
            let pts = vec![
                pos2(c.x - s * 0.45, c.y - s * 0.72),
                pos2(c.x + s * 0.58, c.y + s * 0.12),
                pos2(c.x + s * 0.05, c.y + s * 0.18),
                pos2(c.x - s * 0.12, c.y + s * 0.72),
            ];
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Move => {
            p.line_segment([pos2(c.x - s * 0.85, c.y), pos2(c.x + s * 0.85, c.y)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.85), pos2(c.x, c.y + s * 0.85)], st);
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let tip = pos2(c.x + dx * s * 0.88, c.y + dy * s * 0.88);
                p.circle_filled(tip, 1.6, col);
            }
        }
        Icon::Rotate => {
            p.circle_stroke(c, s * 0.68, st);
            p.circle_filled(pos2(c.x + s * 0.68, c.y), 2.1, col);
        }
        Icon::Scale => {
            let r = Rect::from_center_size(c, vec2(s * 1.25, s * 1.25));
            p.rect_stroke(r, 2.0, st, StrokeKind::Middle);
            p.rect_filled(Rect::from_center_size(r.right_top(), vec2(4.0, 4.0)), 1.0, col);
        }
        Icon::Mesh3D => {
            let top = pos2(c.x, c.y - s * 0.85);
            let tr = pos2(c.x + s * 0.75, c.y - s * 0.42);
            let br = pos2(c.x + s * 0.75, c.y + s * 0.42);
            let bot = pos2(c.x, c.y + s * 0.85);
            let bl = pos2(c.x - s * 0.75, c.y + s * 0.42);
            let tl = pos2(c.x - s * 0.75, c.y - s * 0.42);
            p.add(Shape::closed_line(vec![top, tr, br, bot, bl, tl], thin));
            p.line_segment([tl, c], thin);
            p.line_segment([tr, c], thin);
            p.line_segment([c, bot], thin);
        }
        Icon::Light => {
            p.circle_stroke(c, s * 0.36, st);
            for k in 0..8 {
                let a = (k as f32) * std::f32::consts::FRAC_PI_4;
                p.line_segment(
                    [pos2(c.x + a.cos() * s * 0.56, c.y + a.sin() * s * 0.56), pos2(c.x + a.cos() * s * 0.88, c.y + a.sin() * s * 0.88)],
                    thin,
                );
            }
        }
        Icon::Camera => {
            let r = Rect::from_center_size(pos2(c.x - s * 0.15, c.y), vec2(s * 1.15, s * 0.92));
            p.rect_stroke(r, 2.0, thin, StrokeKind::Middle);
            let lens = vec![
                pos2(r.right() + 1.0, c.y - s * 0.25),
                pos2(c.x + s * 0.85, c.y - s * 0.48),
                pos2(c.x + s * 0.85, c.y + s * 0.48),
                pos2(r.right() + 1.0, c.y + s * 0.25),
            ];
            p.add(Shape::closed_line(lens, thin));
        }
        Icon::Rect2D => {
            p.rect_stroke(Rect::from_center_size(c, vec2(s * 1.4, s * 1.1)), 2.5, thin, StrokeKind::Middle);
        }
        Icon::Circle2D => {
            p.circle_stroke(c, s * 0.65, thin);
        }
        Icon::Text => {
            p.line_segment([pos2(c.x - s * 0.65, c.y - s * 0.62), pos2(c.x + s * 0.65, c.y - s * 0.62)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.62), pos2(c.x, c.y + s * 0.68)], st);
        }
        Icon::Particles => {
            p.circle_filled(pos2(c.x - s * 0.35, c.y - s * 0.3), 1.8, col);
            p.circle_filled(pos2(c.x + s * 0.4, c.y - s * 0.1), 1.4, col);
            p.circle_filled(pos2(c.x, c.y + s * 0.42), 1.6, col);
        }
        Icon::Audio => {
            for (dx, h) in [(-0.55, 0.45), (-0.18, 0.85), (0.18, 0.65), (0.55, 0.38)] {
                p.line_segment([pos2(c.x + dx * s, c.y - h * s), pos2(c.x + dx * s, c.y + h * s)], st);
            }
        }
        Icon::Node => {
            p.circle_stroke(c, s * 0.42, thin);
            p.circle_filled(c, s * 0.16, col);
        }
        Icon::Eye => {
            p.circle_stroke(c, s * 0.32, thin);
            let pts = vec![
                pos2(c.x - s * 0.85, c.y),
                pos2(c.x, c.y - s * 0.55),
                pos2(c.x + s * 0.85, c.y),
                pos2(c.x, c.y + s * 0.55),
            ];
            p.add(Shape::closed_line(pts, thin));
        }
        Icon::EyeOff => {
            p.line_segment([pos2(c.x - s * 0.72, c.y - s * 0.65), pos2(c.x + s * 0.72, c.y + s * 0.65)], thin);
            p.circle_stroke(c, s * 0.3, thin);
        }
        Icon::Trash => {
            p.line_segment([pos2(c.x - s * 0.65, c.y - s * 0.48), pos2(c.x + s * 0.65, c.y - s * 0.48)], thin);
            p.rect_stroke(Rect::from_center_size(pos2(c.x, c.y + s * 0.16), vec2(s * 0.95, s * 1.0)), 1.5, thin, StrokeKind::Middle);
        }
        Icon::Duplicate => {
            p.rect_stroke(Rect::from_center_size(pos2(c.x - s * 0.2, c.y - s * 0.2), vec2(s * 0.95, s * 0.95)), 1.5, thin, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(pos2(c.x + s * 0.22, c.y + s * 0.22), vec2(s * 0.95, s * 0.95)), 1.5, thin, StrokeKind::Middle);
        }
        Icon::Undo => {
            let pts = vec![
                pos2(c.x - s * 0.65, c.y - s * 0.15),
                pos2(c.x + s * 0.25, c.y - s * 0.15),
                pos2(c.x + s * 0.65, c.y + s * 0.22),
                pos2(c.x + s * 0.25, c.y + s * 0.58),
            ];
            p.add(Shape::line(pts, st));
            p.line_segment([pos2(c.x - s * 0.65, c.y - s * 0.15), pos2(c.x - s * 0.25, c.y - s * 0.55)], st);
            p.line_segment([pos2(c.x - s * 0.65, c.y - s * 0.15), pos2(c.x - s * 0.25, c.y + s * 0.25)], st);
        }
        Icon::Redo => {
            let pts = vec![
                pos2(c.x + s * 0.65, c.y - s * 0.15),
                pos2(c.x - s * 0.25, c.y - s * 0.15),
                pos2(c.x - s * 0.65, c.y + s * 0.22),
                pos2(c.x - s * 0.25, c.y + s * 0.58),
            ];
            p.add(Shape::line(pts, st));
            p.line_segment([pos2(c.x + s * 0.65, c.y - s * 0.15), pos2(c.x + s * 0.25, c.y - s * 0.55)], st);
            p.line_segment([pos2(c.x + s * 0.65, c.y - s * 0.15), pos2(c.x + s * 0.25, c.y + s * 0.25)], st);
        }
        Icon::Plus => {
            p.line_segment([pos2(c.x - s * 0.65, c.y), pos2(c.x + s * 0.65, c.y)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.65), pos2(c.x, c.y + s * 0.65)], st);
        }
        Icon::Agent => {
            let pts = vec![
                pos2(c.x, c.y - s * 0.85),
                pos2(c.x + s * 0.26, c.y - s * 0.26),
                pos2(c.x + s * 0.85, c.y),
                pos2(c.x + s * 0.26, c.y + s * 0.26),
                pos2(c.x, c.y + s * 0.85),
                pos2(c.x - s * 0.26, c.y + s * 0.26),
                pos2(c.x - s * 0.85, c.y),
                pos2(c.x - s * 0.26, c.y - s * 0.26),
            ];
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Export => {
            p.line_segment([pos2(c.x, c.y + s * 0.45), pos2(c.x, c.y - s * 0.68)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.68), pos2(c.x - s * 0.42, c.y - s * 0.26)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.68), pos2(c.x + s * 0.42, c.y - s * 0.26)], st);
            let tray = vec![
                pos2(c.x - s * 0.72, c.y + s * 0.2),
                pos2(c.x - s * 0.72, c.y + s * 0.72),
                pos2(c.x + s * 0.72, c.y + s * 0.72),
                pos2(c.x + s * 0.72, c.y + s * 0.2),
            ];
            p.add(Shape::line(tray, st));
        }
        Icon::Shot => {
            p.rect_stroke(Rect::from_center_size(c, vec2(s * 1.55, s * 1.15)), 2.5, thin, StrokeKind::Middle);
            p.circle_stroke(c, s * 0.34, thin);
        }
        Icon::Save => {
            p.rect_stroke(Rect::from_center_size(c, vec2(s * 1.35, s * 1.35)), 2.0, thin, StrokeKind::Middle);
            p.rect_filled(Rect::from_center_size(pos2(c.x, c.y - s * 0.34), vec2(s * 0.72, s * 0.38)), 1.0, col);
        }
        Icon::Grid => {
            let r = Rect::from_center_size(c, vec2(s * 1.35, s * 1.35));
            p.rect_stroke(r, 1.5, thin, StrokeKind::Middle);
            p.line_segment([pos2(c.x, r.top()), pos2(c.x, r.bottom())], thin);
            p.line_segment([pos2(r.left(), c.y), pos2(r.right(), c.y)], thin);
        }
        Icon::Search => {
            p.circle_stroke(pos2(c.x - s * 0.15, c.y - s * 0.15), s * 0.5, st);
            p.line_segment([pos2(c.x + s * 0.22, c.y + s * 0.22), pos2(c.x + s * 0.75, c.y + s * 0.75)], st);
        }
        Icon::Terrain => {
            let pts = vec![
                pos2(c.x - s * 0.85, c.y + s * 0.55),
                pos2(c.x - s * 0.25, c.y - s * 0.55),
                pos2(c.x + s * 0.12, c.y + s * 0.1),
                pos2(c.x + s * 0.45, c.y - s * 0.3),
                pos2(c.x + s * 0.85, c.y + s * 0.55),
            ];
            p.add(Shape::line(pts, st));
        }
        Icon::Brush => {
            p.line_segment([pos2(c.x - s * 0.55, c.y + s * 0.55), pos2(c.x + s * 0.65, c.y - s * 0.65)], st);
            p.circle_filled(pos2(c.x - s * 0.55, c.y + s * 0.55), s * 0.24, col);
        }
        Icon::Airbrush => {
            p.circle_stroke(c, s * 0.62, thin);
            p.circle_filled(c, s * 0.22, col);
            for (dx, dy) in [(-0.35, -0.35), (0.38, -0.22), (-0.25, 0.36), (0.32, 0.34)] {
                p.circle_filled(pos2(c.x + dx * s, c.y + dy * s), 1.0, col);
            }
        }
        Icon::Pixel => {
            let d = s * 0.36;
            let sz = vec2(s * 0.56, s * 0.56);
            p.rect_filled(Rect::from_center_size(pos2(c.x - d, c.y - d), sz), 0.5, col);
            p.rect_filled(Rect::from_center_size(pos2(c.x + d, c.y + d), sz), 0.5, col);
            p.rect_stroke(Rect::from_center_size(pos2(c.x + d, c.y - d), sz), 0.5, thin, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(pos2(c.x - d, c.y + d), sz), 0.5, thin, StrokeKind::Middle);
        }
        Icon::Eraser => {
            let pts = vec![
                pos2(c.x - s * 0.65, c.y + s * 0.15),
                pos2(c.x + s * 0.15, c.y - s * 0.65),
                pos2(c.x + s * 0.72, c.y - s * 0.08),
                pos2(c.x - s * 0.08, c.y + s * 0.72),
            ];
            p.add(Shape::closed_line(pts, st));
            p.line_segment([pos2(c.x - s * 0.65, c.y + s * 0.72), pos2(c.x + s * 0.65, c.y + s * 0.72)], thin);
        }
        Icon::Fill => {
            let pts = vec![
                pos2(c.x - s * 0.6, c.y),
                pos2(c.x, c.y - s * 0.62),
                pos2(c.x + s * 0.52, c.y - s * 0.08),
                pos2(c.x - s * 0.08, c.y + s * 0.52),
            ];
            p.add(Shape::closed_line(pts, st));
            p.circle_filled(pos2(c.x + s * 0.55, c.y + s * 0.45), s * 0.2, col);
        }
        Icon::Eyedropper => {
            p.line_segment([pos2(c.x - s * 0.6, c.y + s * 0.6), pos2(c.x + s * 0.45, c.y - s * 0.45)], st);
            p.circle_stroke(pos2(c.x + s * 0.52, c.y - s * 0.52), s * 0.24, st);
        }
        Icon::Line => {
            p.line_segment([pos2(c.x - s * 0.72, c.y + s * 0.62), pos2(c.x + s * 0.72, c.y - s * 0.62)], st);
            p.circle_filled(pos2(c.x - s * 0.72, c.y + s * 0.62), 1.8, col);
            p.circle_filled(pos2(c.x + s * 0.72, c.y - s * 0.62), 1.8, col);
        }
        Icon::Layers => {
            for dy in [-0.36, 0.0, 0.36] {
                let pts = vec![
                    pos2(c.x, c.y + (dy - 0.24) * s),
                    pos2(c.x + s * 0.75, c.y + dy * s),
                    pos2(c.x, c.y + (dy + 0.24) * s),
                    pos2(c.x - s * 0.75, c.y + dy * s),
                ];
                p.add(Shape::closed_line(pts, thin));
            }
        }
        Icon::Sculpt => {
            p.circle_stroke(c, s * 0.72, st);
            p.circle_filled(pos2(c.x - s * 0.18, c.y - s * 0.18), s * 0.22, col);
        }
        Icon::Subdivide => {
            let r = Rect::from_center_size(c, vec2(s * 1.4, s * 1.4));
            p.rect_stroke(r, 1.5, thin, StrokeKind::Middle);
            p.line_segment([pos2(c.x, r.top()), pos2(c.x, r.bottom())], thin);
            p.line_segment([pos2(r.left(), c.y), pos2(r.right(), c.y)], thin);
            p.circle_filled(c, 2.0, col);
        }
        Icon::Extrude => {
            let b = Rect::from_center_size(pos2(c.x, c.y + s * 0.3), vec2(s * 1.15, s * 0.75));
            p.rect_stroke(b, 1.5, thin, StrokeKind::Middle);
            p.line_segment([pos2(c.x, c.y + s * 0.05), pos2(c.x, c.y - s * 0.75)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.75), pos2(c.x - s * 0.35, c.y - s * 0.4)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.75), pos2(c.x + s * 0.35, c.y - s * 0.4)], st);
        }
        Icon::Mirror => {
            p.line_segment([pos2(c.x, c.y - s * 0.8), pos2(c.x, c.y + s * 0.8)], thin);
            let l = vec![pos2(c.x - s * 0.2, c.y - s * 0.45), pos2(c.x - s * 0.75, c.y), pos2(c.x - s * 0.2, c.y + s * 0.45)];
            let r = vec![pos2(c.x + s * 0.2, c.y - s * 0.45), pos2(c.x + s * 0.75, c.y), pos2(c.x + s * 0.2, c.y + s * 0.45)];
            p.add(Shape::closed_line(l, thin));
            p.add(Shape::closed_line(r, thin));
        }
        Icon::Import => {
            p.line_segment([pos2(c.x, c.y - s * 0.72), pos2(c.x, c.y + s * 0.35)], st);
            p.line_segment([pos2(c.x, c.y + s * 0.35), pos2(c.x - s * 0.38, c.y - s * 0.05)], st);
            p.line_segment([pos2(c.x, c.y + s * 0.35), pos2(c.x + s * 0.38, c.y - s * 0.05)], st);
            let tray = vec![
                pos2(c.x - s * 0.7, c.y + s * 0.25),
                pos2(c.x - s * 0.7, c.y + s * 0.72),
                pos2(c.x + s * 0.7, c.y + s * 0.72),
                pos2(c.x + s * 0.7, c.y + s * 0.25),
            ];
            p.add(Shape::line(tray, st));
        }
    }
}
