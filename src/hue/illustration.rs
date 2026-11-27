//! Native, resolution-independent illustrations for the Hue setup pages.
use super::*;

pub fn draw(s: &mut Scene, card: Rect, art: &str, phase: f32) {
    let cx = (card.left + card.right) / 2;
    let cy = (card.top + card.bottom) / 2;
    let mint = [132, 224, 200];
    let ink = [40, 59, 72];
    let ivory = [229, 236, 237];
    let pulse = ((phase * std::f32::consts::TAU).cos() + 1.) / 2.;
    s.dot(cx, cy, 111, [39, 51, 64]);
    s.dot(cx, cy, 92, [42, 56, 69]);
    if art == "network" {
        s.round(Rect::new(cx - 86, cy - 18, 126, 76), 10, [178, 198, 208]);
        s.round(Rect::new(cx - 80, cy - 12, 114, 63), 7, [42, 74, 85]);
        for r in [17, 28, 39] {
            let mut prev = None;
            for t in 0..=22 {
                let ang = std::f32::consts::PI * (1.22 + 0.56 * t as f32 / 22.);
                let pt = (
                    cx - 23 + (r as f32 * ang.cos()) as i32,
                    cy + 38 + (r as f32 * ang.sin()) as i32,
                );
                if let Some((x, y)) = prev {
                    s.stroke(x, y, pt.0, pt.1, 3, mint);
                }
                prev = Some(pt);
            }
        }
        s.dot(cx - 23, cy + 36, 4, mint);
        s.round(Rect::new(cx - 96, cy + 58, 146, 8), 6, ivory);
        s.round(Rect::new(cx + 53, cy - 77, 6, 52), 5, ivory);
        s.round(Rect::new(cx + 96, cy - 67, 6, 43), 5, ivory);
        s.round(Rect::new(cx + 36, cy - 31, 78, 24), 10, [181, 201, 210]);
        for offset in [48, 58, 68] {
            s.dot(cx + offset, cy - 19, 2, ink);
        }
        return;
    }
    let bx = cx - 55;
    let by = cy - 50;
    if art == "discovery" {
        let radius = 75 + (phase * 28.) as i32;
        s.ring(cx, cy + 5, radius, [66, 103, 110]);
        s.ring(cx, cy + 5, 79, [65, 98, 107]);
    }
    s.round(Rect::new(bx + 3, by + 9, 112, 112), 27, [26, 35, 46]);
    s.round(Rect::new(bx, by + 4, 112, 112), 26, [161, 184, 193]);
    s.round(Rect::new(bx, by, 112, 111), 26, ivory);
    for dx in [39, 56, 73] {
        s.dot(bx + dx, by + 14, 3, [80, 164, 202]);
    }
    s.dot(cx + 1, cy + 7, 30, [192, 207, 214]);
    s.dot(cx + 1, cy + 5, 27, [248, 249, 245]);
    s.ring(cx + 1, cy + 5, 18, [208, 218, 223]);
    if art == "press" {
        let dy = (pulse * 23.) as i32;
        let tx = cx + 1 + dy / 2;
        let ty = cy + 8 + dy;
        if dy < 7 {
            s.ring(cx + 1, cy + 6, 32 + (7 - dy), [89, 175, 168]);
        }
        let skin = [235, 183, 153];
        let shade = [203, 145, 125];
        s.stroke(tx + 2, ty + 2, tx + 30, ty + 43, 16, shade);
        s.stroke(tx, ty, tx + 29, ty + 42, 13, skin);
        s.dot(tx, ty, 6, skin);
        s.round(Rect::new(tx + 19, ty + 29, 44, 46), 22, skin);
        for i in 0..3 {
            s.stroke(
                tx + 23 + i * 9,
                ty + 27 - i * 2,
                tx + 34 + i * 9,
                ty + 45,
                9,
                skin,
            );
        }
        s.stroke(tx + 36, ty + 58, tx + 58, ty + 86, 27, skin);
        s.stroke(tx + 50, ty + 75, tx + 66, ty + 96, 32, [116, 146, 190]);
    } else if art == "synced" {
        s.dot(cx + 51, cy + 51, 25, [75, 179, 132]);
        s.stroke(cx + 40, cy + 51, cx + 48, cy + 59, 4, [255; 3]);
        s.stroke(cx + 48, cy + 59, cx + 63, cy + 42, 4, [255; 3]);
    }
}
