//! Draws every gun side on, as the game places it (barrel meant to point right, +x), into one PNG.
//! A simple software rasteriser, so the picture is plain and bright: `cargo run -p afterglow-look --example gunprofile out.png`.
use afterglow_look::{gun_frame, Model, GUNS};
use glam::{Vec2, Vec3};
fn main() {
    let out = std::env::args().nth(1).unwrap_or("guns.png".into());
    let (cw, ch) = (640u32, 260u32);
    let mut img = image::RgbImage::from_pixel(cw * 2, ch * 4, image::Rgb([235, 235, 240]));
    for (i, (bytes, len, turn)) in GUNS.iter().enumerate() {
        let m = Model::from_glb(bytes).unwrap();
        let f = gun_frame(&m, *len, *turn);
        let mesh = m.merged();
        let (ox, oy) = ((i as u32 % 2) * cw, (i as u32 / 2) * ch);
        let scale = 560.0;
        let mut depth = vec![f32::MIN; (cw * ch) as usize];
        let to = |p: Vec3| Vec2::new(cw as f32 / 2.0 + p.x * scale, ch as f32 / 2.0 - p.z * scale);
        let light = Vec3::new(0.3, -0.8, 0.5).normalize();
        for t in mesh.indices.chunks(3) {
            let v: Vec<_> = t.iter().map(|&k| &mesh.vertices[k as usize]).collect();
            let w: Vec<Vec3> = v.iter().map(|v| f.transform_point3(Vec3::from(v.pos))).collect();
            let n = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero();
            let shade = 0.45 + 0.55 * n.dot(light).abs();
            let c = Vec3::from(v[0].color) * shade;
            let s: Vec<Vec2> = w.iter().map(|&p| to(p)).collect();
            let area = (s[1] - s[0]).perp_dot(s[2] - s[0]);
            if area.abs() < 1e-6 { continue; }
            let (x0, x1) = (s.iter().map(|p| p.x).fold(f32::MAX, f32::min).max(0.0) as u32, s.iter().map(|p| p.x).fold(f32::MIN, f32::max).min(cw as f32 - 1.0) as u32);
            let (y0, y1) = (s.iter().map(|p| p.y).fold(f32::MAX, f32::min).max(0.0) as u32, s.iter().map(|p| p.y).fold(f32::MIN, f32::max).min(ch as f32 - 1.0) as u32);
            for y in y0..=y1 { for x in x0..=x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let a = (s[2] - s[1]).perp_dot(p - s[1]) / area;
                let b = (s[0] - s[2]).perp_dot(p - s[2]) / area;
                let g = 1.0 - a - b;
                if a < 0.0 || b < 0.0 || g < 0.0 { continue; }
                // Seen from -y looking toward +y: nearer is smaller y.
                let d = -(a * w[0].y + b * w[1].y + g * w[2].y);
                let k = (y * cw + x) as usize;
                if d > depth[k] {
                    depth[k] = d;
                    let px = |c: f32| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
                    img.put_pixel(ox + x, oy + y, image::Rgb([px(c.x), px(c.y), px(c.z)]));
                }
            }}
        }
        // A red arrow on the right: the way the barrel should point.
        for x in cw - 60..cw - 10 { for dy in 0..3 { img.put_pixel(ox + x, oy + 20 + dy, image::Rgb([220, 30, 30])); } }
        for k in 0..10 { for dy in 0..3 { img.put_pixel(ox + cw - 10 - k, oy + 21 - k + dy, image::Rgb([220, 30, 30])); img.put_pixel(ox + cw - 10 - k, oy + 21 + k - dy, image::Rgb([220, 30, 30])); } }
        // A dark border per cell.
        for x in 0..cw { img.put_pixel(ox + x, oy, image::Rgb([60, 60, 70])); }
        for y in 0..ch { img.put_pixel(ox, oy + y, image::Rgb([60, 60, 70])); }
    }
    img.save(&out).unwrap();
}
