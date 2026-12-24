//! O "palco": os dois fones, o som de fora (azul) e a curva do equalizador.
//! Só desenho; os cliques ficam em app.rs. Medidas em pontos, a partir do canto do retângulo recebido.
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

pub const OUT: Color32 = Color32::from_rgb(0x00, 0x78, 0xD4);
pub const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const STRIPE: Color32 = Color32::from_rgb(0x14, 0x3A, 0x59);
const WHITE: Color32 = Color32::WHITE;
const LOW: Color32 = Color32::from_rgb(0xFF, 0xD4, 0x3B);
const VERY_LOW: Color32 = Color32::from_rgb(0xFF, 0x9D, 0x94);

/// Tamanho do desenho de um fone na escala 1 (coordenadas da logo).
const BUD: Vec2 = Vec2::new(78.0, 128.0);

/// Quanto do lado (0 a 1) o som de fora ocupa em cada modo de ruído.
pub fn door(anc: Option<u8>, small: bool) -> f32 {
    match anc {
        Some(1) | Some(4) => 0.10,
        Some(0) => if small { 0.19 } else { 0.25 },
        Some(2) => 1.0,
        _ => 0.0,
    }
}

/// Curva "sai rápido e pousa devagar" (cubic-bezier 0.23,1,0.32,1 aproximada).
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

/// Fundo com o som de fora entrando pelos lados. Devolve a largura do azul em cada lado.
pub fn doors(ui: &egui::Ui, rect: Rect, id: &str, anc: Option<u8>, small: bool, animate: bool) -> f32 {
    let secs = |s: f32| if animate { s } else { 0.0 };
    let half = rect.width() / 2.0;
    let edge = half * ui.ctx().animate_value_with_time(egui::Id::unique((id, "porta")), door(anc, small), secs(0.22));
    let stripes = ui.ctx().animate_bool_with_time(egui::Id::unique((id, "listras")), anc == Some(4), secs(0.2));
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, BG);
    if stripes > 0.0 {
        // adaptativo: o corte varia entre o do ANC e o do desligado
        let w = half * door(Some(0), small);
        for right in [false, true] {
            let area = if right {
                Rect::from_min_max(pos2(rect.right() - w, rect.top()), rect.max)
            } else {
                Rect::from_min_max(rect.min, pos2(rect.left() + w, rect.bottom()))
            };
            let q = ui.painter_at(area);
            q.rect_filled(area, 0.0, STRIPE.gamma_multiply(stripes));
            let lean = rect.height() * 0.45 * if right { -1.0 } else { 1.0 };
            let mut x = area.left() - rect.height() * 0.45;
            while x < area.right() + rect.height() * 0.45 {
                q.line_segment([pos2(x + lean, area.top()), pos2(x, area.bottom())], Stroke::new(9.0, OUT.gamma_multiply(stripes)));
                x += 24.0;
            }
        }
    }
    p.rect_filled(Rect::from_min_size(rect.min, vec2(edge, rect.height())), 0.0, OUT);
    p.rect_filled(Rect::from_min_max(pos2(rect.right() - edge, rect.top()), rect.max), 0.0, OUT);
    edge
}

pub fn bud_rect(min: Pos2, height: f32) -> Rect {
    Rect::from_min_size(min, BUD * (height / BUD.y))
}

/// Um fone. A parte branca é a bateria (`level` de 0 a 100); `bg` é a cor atrás dele; `tap` marca onde tocar.
pub fn bud(p: &Painter, r: Rect, right: bool, level: f32, bg: Color32, tap: bool) {
    let s = r.height() / BUD.y;
    // coordenadas da logo: o desenho começa em (40, 70)
    let at = |x: f32, y: f32| {
        let x = if right { BUD.x - (x - 40.0) } else { x - 40.0 };
        r.min + vec2(x, y - 70.0) * s
    };
    let shape = |p: &Painter, c: Color32| {
        p.rect_filled(Rect::from_two_pos(at(46.0, 100.0), at(72.0, 196.0)), 13.0 * s, c);
        p.circle_filled(at(75.0, 104.0), 32.0 * s, c);
    };
    let empty = bg.lerp_to_gamma(WHITE, 0.36);
    let full = p.with_clip_rect(Rect::from_min_max(pos2(r.left(), at(0.0, 196.0 - 126.0 * level / 100.0).y), r.max + vec2(1.0, 1.0)).intersect(p.clip_rect()));
    shape(p, empty);
    shape(&full, WHITE);
    p.circle_filled(at(100.0, 100.0), 18.5 * s, bg);
    p.circle_filled(at(100.0, 100.0), 14.0 * s, empty);
    full.circle_filled(at(100.0, 100.0), 14.0 * s, WHITE);
    p.circle_filled(at(59.0, 173.0), 5.0 * s, OUT);
    if tap {
        p.circle_stroke(at(59.0, 142.0), 9.0 * s, Stroke::new(3.5 * s, Color32::from_gray(0x11)));
    }
}

/// O estojo. `t` = 1 pequeno (ao lado da leitura), 0 grande (procurando o fone).
pub fn case(p: &Painter, stage: Rect, t: f32) {
    let big = Rect::from_min_size(stage.min + vec2(255.0, 160.0), vec2(210.0, 112.0));
    let small = Rect::from_min_size(stage.min + vec2(297.0, 253.0), vec2(42.0, 22.0));
    let r = Rect::from_min_max(big.min.lerp(small.min, t), big.max.lerp(small.max, t));
    let k = r.width() / 210.0;
    p.rect(r, 44.0 * k, Color32::from_rgb(0x4B, 0x4D, 0x50), Stroke::new((3.0 * k).max(1.0), WHITE), StrokeKind::Inside);
    p.circle_filled(r.center(), (5.0 * k).max(1.0), WHITE);
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("sb".into()))
}

pub fn level_color(v: Option<u8>) -> Color32 {
    match v {
        Some(v) if v <= 10 => VERY_LOW,
        Some(v) if v <= 20 => LOW,
        _ => WHITE,
    }
}

/// "80%" com o raio de carregando; em 20% ou menos ganha fundo escuro para ler por cima do azul.
pub fn percent(p: &Painter, pos: Pos2, align: Align2, v: Option<u8>, charging: bool, size: f32) {
    let col = level_color(v);
    let txt = v.map(|v| format!("{v}%")).unwrap_or("—".into());
    let g = p.layout_no_wrap(txt, semibold(size), col);
    let bolt = p.layout_no_wrap("\u{E945}".into(), FontId::new(size * 0.55, FontFamily::Name("icons".into())), col);
    let extra = if charging { bolt.size().x + 4.0 } else { 0.0 };
    let r = align.anchor_size(pos, g.size() + vec2(extra, 0.0));
    if col != WHITE {
        p.rect_filled(r.expand2(vec2(6.0, 0.0)), 4.0, BG);
    }
    let (gw, bh) = (g.size().x, bolt.size().y);
    p.galley(r.min, g, col);
    if charging {
        p.galley(pos2(r.left() + gw + 4.0, r.center().y - bh / 2.0), bolt, col);
    }
}

// ───────── curva do equalizador (palco grande, 720 de largura) ─────────
/// Altura do 0 dB: a mesma das pontas dos fones.
const ZERO_Y: f32 = 118.0;
const DB: f32 = 4.6;
pub const BAND_W: f32 = 31.0;

pub fn band_x(i: usize) -> f32 {
    220.5 + BAND_W * i as f32
}

pub fn gain_y(g: f32) -> f32 {
    ZERO_Y - g * DB
}

/// Ganho (dB inteiro, -12 a 12) na altura `y` do palco.
pub fn gain_at(y: f32) -> i8 {
    ((ZERO_Y - y) / DB).round().clamp(-12.0, 12.0) as i8
}

/// Linha que liga um fone ao outro. Sem ganhos (curva desconhecida) = pontilhada.
pub fn curve(p: &Painter, stage: Rect, gains: Option<&[i8; 10]>, points: bool) {
    let o = stage.min.to_vec2();
    let (a, b) = (pos2(184.0, ZERO_Y) + o, pos2(536.0, ZERO_Y) + o);
    let Some(g) = gains else {
        p.extend(Shape::dotted_line(&[a, b], WHITE, 8.0, 1.5));
        return;
    };
    let mut k = vec![a];
    k.extend(g.iter().enumerate().map(|(i, &v)| pos2(band_x(i), gain_y(v as f32)) + o));
    k.push(b);
    if points {
        p.line_segment([pos2(205.0, ZERO_Y) + o, pos2(515.0, ZERO_Y) + o], Stroke::new(1.0, WHITE.gamma_multiply(0.45)));
    }
    p.add(Shape::line(spline(&k), Stroke::new(3.0, WHITE)));
    if points {
        for q in &k[1..11] {
            p.circle(*q, 6.0, WHITE, Stroke::new(2.0, BG));
        }
    }
}

/// Curva suave que passa por todos os pontos (Catmull-Rom).
fn spline(k: &[Pos2]) -> Vec<Pos2> {
    let mut out = vec![k[0]];
    for i in 0..k.len() - 1 {
        let (b, c) = (k[i].to_vec2(), k[i + 1].to_vec2());
        let a = k[i.saturating_sub(1)].to_vec2();
        let d = k[(i + 2).min(k.len() - 1)].to_vec2();
        for s in 1..=10 {
            let t = s as f32 / 10.0;
            let v = (b * 2.0 + (c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t * t + (b * 3.0 - a - c * 3.0 + d) * t * t * t) * 0.5;
            out.push(v.to_pos2());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ganho_e_altura_se_invertem() {
        for g in -12..=12 {
            assert_eq!(gain_at(gain_y(g as f32)), g);
        }
        assert_eq!((gain_at(-500.0), gain_at(900.0)), (12, -12));
    }
    #[test]
    fn curva_passa_pelos_pontos() {
        let k = [pos2(0.0, 0.0), pos2(10.0, 5.0), pos2(20.0, -5.0)];
        let s = spline(&k);
        for q in k {
            assert!(s.iter().any(|x| x.distance(q) < 0.01));
        }
    }
}
