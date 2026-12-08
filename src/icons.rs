//! 툴바·탭에 쓰는 아이콘. 글꼴에 기대지 않고 선과 도형으로 직접 그려서
//! 어느 PC 에서나 똑같이, 크기를 바꿔도 선명하게 보인다.
//! 좌표는 24×24 칸을 기준으로 적고, 그릴 때 실제 크기에 맞춰 늘린다.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Open,
    Save,
    Book,
    Hammer,
    Play,
    Stop,
    StepInto,
    StepOver,
    StepBack,
    Restart,
    Help,
    File,
    NewFile,
    Refresh,
}

/// 24칸 좌표계 → 화면 좌표
struct G {
    o: Pos2,
    s: f32,
    stroke: Stroke,
    col: Color32,
}

impl G {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.o + vec2(x, y) * self.s
    }
    fn pts(&self, v: &[(f32, f32)]) -> Vec<Pos2> {
        v.iter().map(|&(x, y)| self.p(x, y)).collect()
    }
    fn line(&self, out: &mut Vec<Shape>, v: &[(f32, f32)]) {
        out.push(Shape::line(self.pts(v), self.stroke));
    }
    fn closed(&self, out: &mut Vec<Shape>, v: &[(f32, f32)]) {
        out.push(Shape::closed_line(self.pts(v), self.stroke));
    }
    fn fill(&self, out: &mut Vec<Shape>, v: &[(f32, f32)]) {
        out.push(Shape::convex_polygon(self.pts(v), self.col, Stroke::new(self.stroke.width * 0.8, self.col)));
    }
    fn dot(&self, out: &mut Vec<Shape>, x: f32, y: f32, r: f32) {
        out.push(Shape::circle_filled(self.p(x, y), r * self.s, self.col));
    }
    fn circle(&self, out: &mut Vec<Shape>, x: f32, y: f32, r: f32) {
        out.push(Shape::circle_stroke(self.p(x, y), r * self.s, self.stroke));
    }
}

/// 원호 위의 점들 (각도는 화면 기준: 0 = 오른쪽, π/2 = 아래)
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() / TAU) * 48.0).ceil().max(4.0) as usize;
    (0..=n).map(|i| a0 + (a1 - a0) * i as f32 / n as f32).map(|a| (cx + r * a.cos(), cy + r * a.sin())).collect()
}

/// (x, y) 끝에서 (dx, dy) 방향을 가리키는 화살촉
fn head(x: f32, y: f32, dx: f32, dy: f32, len: f32) -> [(f32, f32); 3] {
    let l = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = (dx / l, dy / l);
    let (px, py) = (-uy, ux);
    [(x - ux * len + px * len, y - uy * len + py * len), (x, y), (x - ux * len - px * len, y - uy * len - py * len)]
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, col: Color32) {
    let size = rect.width().min(rect.height());
    let s = size / 24.0;
    let g = G { o: rect.center() - vec2(12.0, 12.0) * s, s, stroke: Stroke::new((1.7 * s).max(1.2), col), col };
    let mut o: Vec<Shape> = Vec::new();
    match icon {
        Icon::Open => {
            g.closed(&mut o, &[(3.0, 6.0), (9.0, 6.0), (11.0, 8.5), (21.0, 8.5), (21.0, 19.0), (3.0, 19.0)]);
            g.line(&mut o, &[(3.0, 11.5), (21.0, 11.5)]);
        }
        Icon::Save => {
            g.closed(&mut o, &[(4.0, 4.0), (16.5, 4.0), (20.0, 7.5), (20.0, 20.0), (4.0, 20.0)]);
            g.line(&mut o, &[(8.0, 4.0), (8.0, 8.5), (15.0, 8.5), (15.0, 4.0)]);
            g.line(&mut o, &[(7.5, 20.0), (7.5, 13.5), (16.5, 13.5), (16.5, 20.0)]);
        }
        Icon::Book => {
            g.closed(&mut o, &[(2.5, 5.0), (8.5, 5.0), (12.0, 7.5), (12.0, 20.0), (8.5, 18.0), (2.5, 18.0)]);
            g.closed(&mut o, &[(21.5, 5.0), (15.5, 5.0), (12.0, 7.5), (12.0, 20.0), (15.5, 18.0), (21.5, 18.0)]);
        }
        Icon::Hammer => {
            // 망치를 똑바로 세운 모양으로 적고 40° 기울인다
            let (c, sn) = ((-0.7f32).cos(), (-0.7f32).sin());
            let rot = |v: &[(f32, f32)]| -> Vec<(f32, f32)> {
                v.iter().map(|&(x, y)| (12.0 + (x - 12.0) * c - (y - 12.0) * sn, 12.0 + (x - 12.0) * sn + (y - 12.0) * c)).collect()
            };
            g.closed(&mut o, &rot(&[(4.0, 2.5), (20.0, 2.5), (20.0, 8.5), (4.0, 8.5)]));
            let h = rot(&[(12.0, 8.5), (12.0, 23.0)]);
            o.push(Shape::line(g.pts(&h), Stroke::new(g.stroke.width * 1.5, col)));
        }
        Icon::Play => g.fill(&mut o, &[(7.5, 4.5), (19.5, 12.0), (7.5, 19.5)]),
        Icon::Stop => {
            o.push(Shape::rect_filled(Rect::from_min_max(g.p(6.0, 6.0), g.p(18.0, 18.0)), 2.5 * s, col));
        }
        Icon::StepInto => {
            g.line(&mut o, &[(12.0, 3.0), (12.0, 13.5)]);
            g.line(&mut o, &head(12.0, 13.5, 0.0, 1.0, 4.0));
            g.dot(&mut o, 12.0, 19.5, 2.3);
        }
        Icon::StepOver => {
            g.line(&mut o, &arc(12.0, 12.5, 7.5, PI, TAU));
            g.line(&mut o, &head(19.5, 13.0, 0.0, 1.0, 3.6));
            g.dot(&mut o, 12.0, 19.5, 2.3);
        }
        Icon::StepBack => {
            g.line(&mut o, &head(4.0, 9.0, -1.0, 0.0, 4.5));
            let mut p = vec![(4.0, 9.0), (14.0, 9.0)];
            p.extend(arc(14.0, 14.25, 5.25, -FRAC_PI_2, FRAC_PI_2));
            p.push((9.0, 19.5));
            g.line(&mut o, &p);
        }
        Icon::Restart => {
            let a0 = -PI * 0.8;
            g.line(&mut o, &arc(12.0, 12.5, 8.0, a0, PI * 0.95));
            let (x, y) = (12.0 + 8.0 * a0.cos(), 12.5 + 8.0 * a0.sin());
            g.line(&mut o, &head(x, y, a0.sin(), -a0.cos(), 4.0));
        }
        Icon::Help => {
            g.circle(&mut o, 12.0, 12.0, 9.5);
            let mut p = arc(12.0, 9.5, 3.0, PI * 1.1, PI * 2.3);
            p.push((12.0, 14.0));
            g.line(&mut o, &p);
            g.dot(&mut o, 12.0, 17.3, 1.3);
        }
        Icon::File => {
            g.closed(&mut o, &[(5.5, 3.0), (14.0, 3.0), (18.5, 7.5), (18.5, 21.0), (5.5, 21.0)]);
            g.line(&mut o, &[(14.0, 3.0), (14.0, 7.5), (18.5, 7.5)]);
        }
        Icon::NewFile => {
            g.line(&mut o, &[(13.0, 21.0), (4.5, 21.0), (4.5, 3.0), (13.0, 3.0), (17.5, 7.5), (17.5, 12.0)]);
            g.line(&mut o, &[(13.0, 3.0), (13.0, 7.5), (17.5, 7.5)]);
            g.line(&mut o, &[(18.0, 14.5), (18.0, 22.0)]);
            g.line(&mut o, &[(14.25, 18.25), (21.75, 18.25)]);
        }
        Icon::Refresh => {
            let a0 = -PI * 0.35;
            g.line(&mut o, &arc(12.0, 12.0, 7.5, a0, a0 + PI * 1.6));
            let (x, y) = (12.0 + 7.5 * a0.cos(), 12.0 + 7.5 * a0.sin());
            g.line(&mut o, &head(x, y, a0.sin(), -a0.cos(), 3.8));
        }
    }
    painter.extend(o);
}
