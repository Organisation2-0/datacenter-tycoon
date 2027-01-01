//! Kleiner Mesh-Baukasten: sammelt Quader, Zylinder, Ringe usw. in **einem** Vertex-Puffer.
//!
//! Viele Kleinteile (z. B. 100 Kühlrippen) werden so zu einem einzigen Mesh zusammengefasst,
//! was Draw-Calls spart. UVs werden in Weltmaßstab (`uv_per_meter`) erzeugt, damit kachelbare
//! Texturen auf allen Teilen gleich groß erscheinen.

use bevy::asset::RenderAssetUsages;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

pub struct MeshBuilder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    /// Texturwiederholungen pro Meter.
    pub uv_per_meter: f32,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            uv_per_meter: 4.0,
        }
    }

    pub fn with_uv_scale(mut self, uv_per_meter: f32) -> Self {
        self.uv_per_meter = uv_per_meter;
        self
    }

    fn push_vertex(&mut self, p: Vec3, n: Vec3, uv: Vec2) -> u32 {
        let index = self.positions.len() as u32;
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.uvs.push(uv.to_array());
        index
    }

    /// Viereck aus vier Ecken (gegen den Uhrzeigersinn, von der Normalenseite aus gesehen).
    pub fn quad(&mut self, corners: [Vec3; 4], normal: Vec3, uvs: [Vec2; 4]) {
        let base = self.positions.len() as u32;
        for (p, uv) in corners.into_iter().zip(uvs) {
            self.push_vertex(p, normal, uv);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Achsenparalleler Quader.
    pub fn cuboid(&mut self, center: Vec3, size: Vec3) {
        self.cuboid_affine(Affine3A::from_translation(center), size);
    }

    /// Quader mit beliebiger Starrkörper-Transformation (Rotation + Translation).
    pub fn cuboid_affine(&mut self, xf: Affine3A, size: Vec3) {
        let h = size * 0.5;
        // (Normale, Tangente u, Bitangente v) mit u × v = n → CCW-Wicklung nach außen.
        const FACES: [(Vec3, Vec3, Vec3); 6] = [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (Vec3::NEG_Z, Vec3::Y, Vec3::X),
        ];
        for (n, u, v) in FACES {
            let hn = (n * h).length();
            let hu = (u * h).length();
            let hv = (v * h).length();
            let c = n * hn;
            let local = [
                c - u * hu - v * hv,
                c + u * hu - v * hv,
                c + u * hu + v * hv,
                c - u * hu + v * hv,
            ];
            let s = self.uv_per_meter;
            let uvs = [
                Vec2::new(0.0, 0.0),
                Vec2::new(2.0 * hu * s, 0.0),
                Vec2::new(2.0 * hu * s, 2.0 * hv * s),
                Vec2::new(0.0, 2.0 * hv * s),
            ];
            let world = local.map(|p| xf.transform_point3(p));
            let normal = xf.transform_vector3(n).normalize();
            self.quad(world, normal, uvs);
        }
    }

    /// Zylinder entlang der lokalen Y-Achse, zentriert in `center`.
    pub fn cylinder(&mut self, xf: Affine3A, radius: f32, height: f32, segments: u32) {
        self.ring(xf, 0.0, radius, height, segments);
    }

    /// Hohlzylinder (Rohr/Lüfterrahmen) entlang Y. `inner = 0` ergibt einen Vollzylinder.
    pub fn ring(&mut self, xf: Affine3A, inner: f32, outer: f32, height: f32, segments: u32) {
        let hy = height * 0.5;
        let s = self.uv_per_meter;
        let point = |r: f32, a: f32, y: f32| Vec3::new(r * a.cos(), y, r * a.sin());
        let tf = |p: Vec3| xf.transform_point3(p);
        let tn = |n: Vec3| xf.transform_vector3(n).normalize();

        for i in 0..segments {
            let a0 = i as f32 / segments as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let u0 = a0 * outer * s;
            let u1 = a1 * outer * s;

            // Außenmantel.
            let n0 = Vec3::new(a0.cos(), 0.0, a0.sin());
            let n1 = Vec3::new(a1.cos(), 0.0, a1.sin());
            self.side_quad(
                [
                    tf(point(outer, a0, -hy)),
                    tf(point(outer, a0, hy)),
                    tf(point(outer, a1, hy)),
                    tf(point(outer, a1, -hy)),
                ],
                [tn(n0), tn(n0), tn(n1), tn(n1)],
                [u0, u1],
                height * s,
            );

            // Innenmantel (zeigt nach innen).
            if inner > 0.0 {
                self.side_quad(
                    [
                        tf(point(inner, a1, -hy)),
                        tf(point(inner, a1, hy)),
                        tf(point(inner, a0, hy)),
                        tf(point(inner, a0, -hy)),
                    ],
                    [tn(-n1), tn(-n1), tn(-n0), tn(-n0)],
                    [u1, u0],
                    height * s,
                );
            }

            // Deckel oben (+Y) und unten (−Y) als Ringsegment.
            for (y, n) in [(hy, Vec3::Y), (-hy, Vec3::NEG_Y)] {
                let (o0, o1, i0, i1) = (
                    point(outer, a0, y),
                    point(outer, a1, y),
                    point(inner, a0, y),
                    point(inner, a1, y),
                );
                let corners = if n.y > 0.0 {
                    [i0, i1, o1, o0]
                } else {
                    [i1, i0, o0, o1]
                };
                let uvs = corners.map(|p| Vec2::new(p.x, p.z) * s);
                self.quad(corners.map(tf), tn(n), uvs);
            }
        }
    }

    /// Mantel-Viereck mit unterschiedlichen Normalen pro Kante (weiche Schattierung).
    fn side_quad(&mut self, p: [Vec3; 4], n: [Vec3; 4], u: [f32; 2], v_len: f32) {
        // Reihenfolge: unten0, oben0, oben1, unten1 → Dreiecke (b0,t0,t1), (b0,t1,b1).
        let base = self.positions.len() as u32;
        self.push_vertex(p[0], n[0], Vec2::new(u[0], 0.0));
        self.push_vertex(p[1], n[1], Vec2::new(u[0], v_len));
        self.push_vertex(p[2], n[2], Vec2::new(u[1], v_len));
        self.push_vertex(p[3], n[3], Vec2::new(u[1], 0.0));
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Wie [`MeshBuilder::build`], aber mit Tangenten – nötig für Raytracing (Solari). Die Daten
    /// werden nur im Render-Speicher gehalten.
    pub fn build_rt(self) -> Mesh {
        let mesh = self.build();
        match mesh.clone().with_generated_tangents() {
            Ok(with_tangents) => with_tangents,
            Err(_) => mesh,
        }
    }

    /// Fertiges Bevy-Mesh erzeugen.
    pub fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// Bequemer Konstruktor für eine Transformation aus Rotation und Position.
pub fn affine(rotation: Quat, translation: Vec3) -> Affine3A {
    Affine3A::from_rotation_translation(rotation, translation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuboid_faces_point_outward() {
        let mut b = MeshBuilder::new();
        b.cuboid(Vec3::ZERO, Vec3::ONE);
        // Jedes Dreieck: Kreuzprodukt der Kanten muss in Richtung der Normalen zeigen.
        for tri in b.indices.chunks(3) {
            let [a, c, d] = [tri[0], tri[1], tri[2]].map(|i| Vec3::from(b.positions[i as usize]));
            let n = Vec3::from(b.normals[tri[0] as usize]);
            assert!((c - a).cross(d - a).dot(n) > 0.0);
        }
    }

    #[test]
    fn cylinder_faces_point_outward() {
        let mut b = MeshBuilder::new();
        b.ring(Affine3A::IDENTITY, 0.3, 1.0, 1.0, 12);
        for tri in b.indices.chunks(3) {
            let [a, c, d] = [tri[0], tri[1], tri[2]].map(|i| Vec3::from(b.positions[i as usize]));
            let n = Vec3::from(b.normals[tri[0] as usize]);
            let area_n = (c - a).cross(d - a);
            if area_n.length() > 1e-6 {
                assert!(area_n.dot(n) > 0.0, "falsche Wicklung");
            }
        }
    }
}
