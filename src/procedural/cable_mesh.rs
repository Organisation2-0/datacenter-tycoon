//! Prozedurale Kabel: kubische Bézier-Kurve mit Durchhang → Röhren-Mesh.
//!
//! Die Röhre wird mit *Parallel-Transport-Frames* entlang der Kurve aufgebaut, damit sie sich
//! nicht verdreht (anders als mit naiven Frenet-Frames bei geraden Abschnitten).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Radius eines Stromkabels (m).
pub const CABLE_RADIUS: f32 = 0.0045;
const SEGMENTS: usize = 28;
const SIDES: usize = 8;

/// Kontrollpunkte eines hängenden Kabels von `a` (Austritt Richtung `a_dir`) nach `b`.
pub fn cable_curve(a: Vec3, a_dir: Vec3, b: Vec3, b_dir: Vec3) -> [Vec3; 4] {
    let length = a.distance(b);
    let reach = 0.08 + 0.15 * length.min(1.5);
    let sag = Vec3::NEG_Y * (0.06 + 0.22 * length);
    [a, a + a_dir * reach + sag, b + b_dir * reach + sag, b]
}

/// Punkt auf einer kubischen Bézier-Kurve.
pub fn bezier(c: &[Vec3; 4], t: f32) -> Vec3 {
    let u = 1.0 - t;
    c[0] * (u * u * u) + c[1] * (3.0 * u * u * t) + c[2] * (3.0 * u * t * t) + c[3] * (t * t * t)
}

/// Gleichmäßig abgetastete Kurvenpunkte.
pub fn sample_curve(c: &[Vec3; 4], segments: usize) -> Vec<Vec3> {
    (0..=segments)
        .map(|i| bezier(c, i as f32 / segments as f32))
        .collect()
}

/// Erzeugt das Röhren-Mesh eines Kabels.
pub fn build_cable_mesh(a: Vec3, a_dir: Vec3, b: Vec3, b_dir: Vec3) -> Mesh {
    let points = sample_curve(&cable_curve(a, a_dir, b, b_dir), SEGMENTS);
    build_tube(&points, CABLE_RADIUS, SIDES)
}

/// Röhre um eine Polylinie.
pub fn build_tube(points: &[Vec3], radius: f32, sides: usize) -> Mesh {
    let n = points.len();
    let mut positions = Vec::with_capacity(n * (sides + 1));
    let mut normals = Vec::with_capacity(n * (sides + 1));
    let mut uvs = Vec::with_capacity(n * (sides + 1));

    // Tangenten.
    let tangents: Vec<Vec3> = (0..n)
        .map(|i| {
            let prev = points[i.saturating_sub(1)];
            let next = points[(i + 1).min(n - 1)];
            (next - prev).normalize_or(Vec3::Z)
        })
        .collect();

    // Start-Normale senkrecht zur ersten Tangente, dann parallel transportieren.
    let mut normal = tangents[0].any_orthonormal_vector();
    for i in 0..n {
        let t = tangents[i];
        normal = (normal - t * normal.dot(t)).normalize_or(t.any_orthonormal_vector());
        let binormal = t.cross(normal);
        for k in 0..=sides {
            let angle = k as f32 / sides as f32 * std::f32::consts::TAU;
            let dir = normal * angle.cos() + binormal * angle.sin();
            positions.push((points[i] + dir * radius).to_array());
            normals.push(dir.to_array());
            uvs.push([k as f32 / sides as f32, i as f32 / (n - 1).max(1) as f32]);
        }
    }

    let ring = (sides + 1) as u32;
    let mut indices = Vec::with_capacity((n - 1) * sides * 6);
    for i in 0..(n as u32 - 1) {
        for k in 0..sides as u32 {
            let v00 = i * ring + k;
            let v01 = i * ring + k + 1;
            let v10 = (i + 1) * ring + k;
            let v11 = (i + 1) * ring + k + 1;
            // Wicklung so, dass die Flächen nach außen zeigen.
            indices.extend_from_slice(&[v00, v11, v10, v00, v01, v11]);
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_hits_endpoints_and_sags() {
        let a = Vec3::new(0.0, 1.0, 0.0);
        let b = Vec3::new(1.0, 1.0, 0.0);
        let c = cable_curve(a, Vec3::Z, b, Vec3::Z);
        assert!(bezier(&c, 0.0).distance(a) < 1e-5);
        assert!(bezier(&c, 1.0).distance(b) < 1e-5);
        assert!(bezier(&c, 0.5).y < 1.0, "Kabel hängt durch");
    }

    #[test]
    fn tube_faces_point_outward() {
        let points: Vec<Vec3> = (0..5).map(|i| Vec3::new(i as f32 * 0.1, 0.0, 0.0)).collect();
        let mesh = build_tube(&points, 0.01, 6);
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("Indizes erwartet")
        };
        for tri in indices.chunks(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| Vec3::from(positions[i as usize]));
            let center_axis = Vec3::new((a.x + b.x + c.x) / 3.0, 0.0, 0.0);
            let outward = (a + b + c) / 3.0 - center_axis;
            assert!((b - a).cross(c - a).dot(outward) > 0.0);
        }
    }
}
