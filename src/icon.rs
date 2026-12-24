// Icono del programa dibujado por código (se usa en la ventana y, desde build.rs, en el .exe).
// Este archivo no puede usar nada del crate: build.rs lo incluye con include!().

/// Devuelve los píxeles RGBA de un icono de n x n.
pub fn icon_rgba(n: u32) -> Vec<u8> {
    let s = n as f32;
    let mut buf = vec![0u8; (n * n * 4) as usize];
    let aa = 1.1 / s;
    for y in 0..n {
        for x in 0..n {
            let px = (x as f32 + 0.5) / s;
            let py = (y as f32 + 0.5) / s;
            let d_bg = ic_round_box(px - 0.5, py - 0.5, 0.47, 0.47, 0.21);
            let a_bg = ic_cov(d_bg, aa);
            if a_bg <= 0.0 {
                continue;
            }
            let t = ((px + py) * 0.5).clamp(0.0, 1.0);
            let c1 = [34.0f32, 197.0, 130.0];
            let c2 = [11.0f32, 110.0, 140.0];
            let mut col = [
                c1[0] + (c2[0] - c1[0]) * t,
                c1[1] + (c2[1] - c1[1]) * t,
                c1[2] + (c2[2] - c1[2]) * t,
            ];
            // Escoba: mango, cerdas y abrazadera; y dos destellos.
            let handle = ic_segment(px, py, 0.71, 0.16, 0.47, 0.52) - 0.045;
            let bristles = ic_convex(px, py, &[(0.31, 0.50), (0.59, 0.63), (0.47, 0.86), (0.15, 0.72)]);
            let spark1 = ic_star(px - 0.75, py - 0.70, 0.12);
            let spark2 = ic_star(px - 0.80, py - 0.42, 0.075);
            let white = ic_cov(handle.min(bristles).min(spark1).min(spark2), aa);
            for c in col.iter_mut() {
                *c += (255.0 - *c) * white;
            }
            let band = ic_segment(px, py, 0.35, 0.50, 0.57, 0.605) - 0.032;
            let b = ic_cov(band, aa);
            let bc = [12.0f32, 120.0, 110.0];
            for i in 0..3 {
                col[i] += (bc[i] - col[i]) * b;
            }
            let i = ((y * n + x) * 4) as usize;
            buf[i] = col[0].round() as u8;
            buf[i + 1] = col[1].round() as u8;
            buf[i + 2] = col[2].round() as u8;
            buf[i + 3] = (a_bg * 255.0).round() as u8;
        }
    }
    buf
}

fn ic_cov(d: f32, aa: f32) -> f32 {
    (0.5 - d / aa).clamp(0.0, 1.0)
}

fn ic_round_box(x: f32, y: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = x.abs() - hx + r;
    let qy = y.abs() - hy + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn ic_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (pax, pay) = (px - ax, py - ay);
    let (bax, bay) = (bx - ax, by - ay);
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn ic_convex(px: f32, py: f32, pts: &[(f32, f32)]) -> f32 {
    let n = pts.len();
    let mut area = 0.0;
    for i in 0..n {
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[(i + 1) % n];
        area += x1 * y2 - x2 * y1;
    }
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    let mut d = f32::MIN;
    for i in 0..n {
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[(i + 1) % n];
        let (ex, ey) = (x2 - x1, y2 - y1);
        let len = (ex * ex + ey * ey).sqrt();
        let (nx, ny) = (ey / len, -ex / len);
        d = d.max(((px - x1) * nx + (py - y1) * ny) * sign);
    }
    d
}

fn ic_star(x: f32, y: f32, r: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let w = r * 0.30;
    let d1 = (ax / r + ay / w - 1.0) * w * 0.9;
    let d2 = (ax / w + ay / r - 1.0) * w * 0.9;
    d1.min(d2)
}
