//! High-poly smooth indexed 3D mesh generator for GPU rendering (cached once on GPU).
use crate::math::Vec3;
use crate::scene::{parse_obj_triangles, sample_terrain_height, MeshShape, SceneNode};
use std::f32::consts::{PI, TAU};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "gui", derive(bytemuck::Pod, bytemuck::Zeroable))]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

pub struct MeshData {
    pub vertices: Vec<GpuVertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    fn new() -> Self {
        Self { vertices: Vec::new(), indices: Vec::new() }
    }

    fn push_tri(&mut self, a: GpuVertex, b: GpuVertex, c: GpuVertex) {
        let base = self.vertices.len() as u32;
        self.vertices.push(a);
        self.vertices.push(b);
        self.vertices.push(c);
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn push_quad(&mut self, a: GpuVertex, b: GpuVertex, c: GpuVertex, d: GpuVertex) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&[a, b, c, d]);
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

pub fn build_high_poly_mesh(node: &SceneNode) -> MeshData {
    match node.mesh {
        MeshShape::Box => beveled_box(0.5, 0.055, 3),
        MeshShape::Sphere => uv_sphere(48, 32),
        MeshShape::Capsule => smooth_capsule(48, 24),
        MeshShape::Cylinder => smooth_cylinder(48),
        MeshShape::Cone => smooth_cone(48),
        MeshShape::Torus => smooth_torus(48, 24),
        MeshShape::Plane => subdivided_plane(4),
        MeshShape::Wedge => smooth_wedge(),
        MeshShape::Arch => curved_arch(24),
        MeshShape::Stairs => smooth_stairs(12),
        MeshShape::Tree => sculpted_pine_tree(24),
        MeshShape::Rock => sculpted_rock(32, 24),
        MeshShape::Terrain => smooth_terrain(64, node.terrain_seed, node.terrain_height, node.scale),
        MeshShape::CustomObj => {
            if let Some(ref src) = node.obj_data {
                let raw = parse_obj_triangles(src);
                if !raw.is_empty() {
                    let mut m = MeshData::new();
                    for [a, b, c] in raw {
                        let n = b.sub(a).cross(c.sub(a)).normalized();
                        let na = [n.x, n.y, n.z];
                        m.push_tri(
                            GpuVertex { pos: [a.x, a.y, a.z], normal: na, uv: [0.0, 0.0] },
                            GpuVertex { pos: [b.x, b.y, b.z], normal: na, uv: [1.0, 0.0] },
                            GpuVertex { pos: [c.x, c.y, c.z], normal: na, uv: [0.5, 1.0] },
                        );
                    }
                    return m;
                }
            }
            beveled_box(0.5, 0.055, 3)
        }
    }
}

/// Smooth rounded/beveled studio cube using a superellipsoid-clamped grid so corners catch clean GGX highlights.
fn beveled_box(half: f32, bevel: f32, seg_per_edge: usize) -> MeshData {
    let mut m = MeshData::new();
    let n = seg_per_edge * 2 + 2; // grid steps per face
    let inner = (half - bevel).max(0.01);

    let faces: [(Vec3, Vec3, Vec3); 6] = [
        (Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(0.0, 0.0, -1.0), Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0)),
        (Vec3::new(0.0, -1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)),
    ];

    for (fnorm, uaxis, vaxis) in faces {
        let base = m.vertices.len() as u32;
        for iy in 0..=n {
            let v = iy as f32 / n as f32;
            let tv = (v * 2.0 - 1.0) * half;
            for ix in 0..=n {
                let u = ix as f32 / n as f32;
                let tu = (u * 2.0 - 1.0) * half;
                let raw = fnorm.scale(half).add(uaxis.scale(tu)).add(vaxis.scale(tv));
                let clamped = Vec3::new(
                    raw.x.clamp(-inner, inner),
                    raw.y.clamp(-inner, inner),
                    raw.z.clamp(-inner, inner),
                );
                let delta = raw.sub(clamped);
                let dlen = delta.len();
                let (pos, normal) = if dlen > 1e-5 {
                    let dir = delta.scale(1.0 / dlen);
                    (clamped.add(dir.scale(bevel)), dir)
                } else {
                    (raw, fnorm)
                };
                m.vertices.push(GpuVertex {
                    pos: [pos.x, pos.y, pos.z],
                    normal: [normal.x, normal.y, normal.z],
                    uv: [u, v],
                });
            }
        }
        let stride = (n + 1) as u32;
        for iy in 0..n as u32 {
            for ix in 0..n as u32 {
                let i0 = base + iy * stride + ix;
                let i1 = i0 + 1;
                let i2 = i0 + stride + 1;
                let i3 = i0 + stride;
                m.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
            }
        }
    }
    m
}

fn subdivided_plane(seg: usize) -> MeshData {
    let mut m = MeshData::new();
    for iz in 0..=seg {
        let v = iz as f32 / seg as f32;
        for ix in 0..=seg {
            let u = ix as f32 / seg as f32;
            m.vertices.push(GpuVertex {
                pos: [u - 0.5, 0.0, v - 0.5],
                normal: [0.0, 1.0, 0.0],
                uv: [u, v],
            });
        }
    }
    let stride = (seg + 1) as u32;
    for iz in 0..seg as u32 {
        for ix in 0..seg as u32 {
            let i0 = iz * stride + ix;
            let i1 = i0 + 1;
            let i2 = i0 + stride + 1;
            let i3 = i0 + stride;
            m.indices.extend_from_slice(&[i0, i2, i1, i0, i3, i2]);
        }
    }
    m
}

fn uv_sphere(slices: usize, stacks: usize) -> MeshData {
    let mut m = MeshData::new();
    for st in 0..=stacks {
        let v = st as f32 / stacks as f32;
        let phi = PI * (v - 0.5);
        for sl in 0..=slices {
            let u = sl as f32 / slices as f32;
            let theta = TAU * u;
            let nx = phi.cos() * theta.cos();
            let ny = phi.sin();
            let nz = phi.cos() * theta.sin();
            m.vertices.push(GpuVertex {
                pos: [nx * 0.5, ny * 0.5, nz * 0.5],
                normal: [nx, ny, nz],
                uv: [u, v],
            });
        }
    }
    let stride = (slices + 1) as u32;
    for st in 0..stacks as u32 {
        for sl in 0..slices as u32 {
            let i0 = st * stride + sl;
            let i1 = i0 + 1;
            let i2 = i0 + stride + 1;
            let i3 = i0 + stride;
            m.indices.extend_from_slice(&[i0, i2, i1, i0, i3, i2]);
        }
    }
    m
}

fn smooth_capsule(slices: usize, stacks: usize) -> MeshData {
    let mut m = MeshData::new();
    let r = 0.34;
    let half_cyl = 0.16;
    for st in 0..=stacks {
        let v = st as f32 / stacks as f32;
        let phi = PI * (v - 0.5);
        let y_off = if phi >= 0.0 { half_cyl } else { -half_cyl };
        for sl in 0..=slices {
            let u = sl as f32 / slices as f32;
            let theta = TAU * u;
            let nx = phi.cos() * theta.cos();
            let ny = phi.sin();
            let nz = phi.cos() * theta.sin();
            m.vertices.push(GpuVertex {
                pos: [nx * r, ny * r + y_off, nz * r],
                normal: [nx, ny, nz],
                uv: [u, v],
            });
        }
    }
    let stride = (slices + 1) as u32;
    for st in 0..stacks as u32 {
        for sl in 0..slices as u32 {
            let i0 = st * stride + sl;
            let i1 = i0 + 1;
            let i2 = i0 + stride + 1;
            let i3 = i0 + stride;
            m.indices.extend_from_slice(&[i0, i2, i1, i0, i3, i2]);
        }
    }
    m
}

fn smooth_cylinder(seg: usize) -> MeshData {
    let mut m = MeshData::new();
    // Side wall
    let base = m.vertices.len() as u32;
    for i in 0..=seg {
        let u = i as f32 / seg as f32;
        let a = u * TAU;
        let (s, c) = a.sin_cos();
        m.vertices.push(GpuVertex { pos: [0.5 * c, -0.5, 0.5 * s], normal: [c, 0.0, s], uv: [u, 0.0] });
        m.vertices.push(GpuVertex { pos: [0.5 * c, 0.5, 0.5 * s], normal: [c, 0.0, s], uv: [u, 1.0] });
    }
    for i in 0..seg as u32 {
        let b0 = base + i * 2;
        let t0 = b0 + 1;
        let b1 = b0 + 2;
        let t1 = b0 + 3;
        m.indices.extend_from_slice(&[b0, t0, t1, b0, t1, b1]);
    }
    // Top and bottom caps
    for (y, ny, flip) in [(0.5_f32, 1.0_f32, false), (-0.5_f32, -1.0_f32, true)] {
        let c_idx = m.vertices.len() as u32;
        m.vertices.push(GpuVertex { pos: [0.0, y, 0.0], normal: [0.0, ny, 0.0], uv: [0.5, 0.5] });
        for i in 0..=seg {
            let a = (i as f32 / seg as f32) * TAU;
            let (s, c) = a.sin_cos();
            m.vertices.push(GpuVertex { pos: [0.5 * c, y, 0.5 * s], normal: [0.0, ny, 0.0], uv: [0.5 + 0.5 * c, 0.5 + 0.5 * s] });
        }
        for i in 0..seg as u32 {
            let v0 = c_idx + 1 + i;
            let v1 = v0 + 1;
            if flip {
                m.indices.extend_from_slice(&[c_idx, v0, v1]);
            } else {
                m.indices.extend_from_slice(&[c_idx, v1, v0]);
            }
        }
    }
    m
}

fn smooth_cone(seg: usize) -> MeshData {
    let mut m = MeshData::new();
    for i in 0..seg {
        let u0 = i as f32 / seg as f32;
        let u1 = (i + 1) as f32 / seg as f32;
        let a0 = u0 * TAU;
        let a1 = u1 * TAU;
        let p0 = [0.5 * a0.cos(), -0.5, 0.5 * a0.sin()];
        let p1 = [0.5 * a1.cos(), -0.5, 0.5 * a1.sin()];
        let n0 = Vec3::new(a0.cos(), 0.5, a0.sin()).normalized();
        let n1 = Vec3::new(a1.cos(), 0.5, a1.sin()).normalized();
        let nt = n0.add(n1).normalized();
        m.push_tri(
            GpuVertex { pos: p0, normal: [n0.x, n0.y, n0.z], uv: [u0, 0.0] },
            GpuVertex { pos: [0.0, 0.5, 0.0], normal: [nt.x, nt.y, nt.z], uv: [(u0 + u1) * 0.5, 1.0] },
            GpuVertex { pos: p1, normal: [n1.x, n1.y, n1.z], uv: [u1, 0.0] },
        );
        m.push_tri(
            GpuVertex { pos: p1, normal: [0.0, -1.0, 0.0], uv: [u1, 0.0] },
            GpuVertex { pos: [0.0, -0.5, 0.0], normal: [0.0, -1.0, 0.0], uv: [0.5, 0.5] },
            GpuVertex { pos: p0, normal: [0.0, -1.0, 0.0], uv: [u0, 0.0] },
        );
    }
    m
}

fn smooth_torus(maj: usize, min: usize) -> MeshData {
    let mut m = MeshData::new();
    let r_maj = 0.36;
    let r_min = 0.14;
    for i in 0..=maj {
        let u = i as f32 / maj as f32;
        let ua = u * TAU;
        let (su, cu) = ua.sin_cos();
        for j in 0..=min {
            let v = j as f32 / min as f32;
            let va = v * TAU;
            let (sv, cv) = va.sin_cos();
            let px = (r_maj + r_min * cv) * cu;
            let py = r_min * sv;
            let pz = (r_maj + r_min * cv) * su;
            let nx = cv * cu;
            let ny = sv;
            let nz = cv * su;
            m.vertices.push(GpuVertex { pos: [px, py, pz], normal: [nx, ny, nz], uv: [u, v] });
        }
    }
    let stride = (min + 1) as u32;
    for i in 0..maj as u32 {
        for j in 0..min as u32 {
            let i0 = i * stride + j;
            let i1 = i0 + stride;
            let i2 = i1 + 1;
            let i3 = i0 + 1;
            m.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
        }
    }
    m
}

fn push_box_part(m: &mut MeshData, center: Vec3, half: Vec3) {
    let p = [
        Vec3::new(center.x - half.x, center.y - half.y, center.z - half.z),
        Vec3::new(center.x + half.x, center.y - half.y, center.z - half.z),
        Vec3::new(center.x + half.x, center.y + half.y, center.z - half.z),
        Vec3::new(center.x - half.x, center.y + half.y, center.z - half.z),
        Vec3::new(center.x - half.x, center.y - half.y, center.z + half.z),
        Vec3::new(center.x + half.x, center.y - half.y, center.z + half.z),
        Vec3::new(center.x + half.x, center.y + half.y, center.z + half.z),
        Vec3::new(center.x - half.x, center.y + half.y, center.z + half.z),
    ];
    let quads = [
        ([4, 5, 6, 7], [0.0, 0.0, 1.0]),
        ([1, 0, 3, 2], [0.0, 0.0, -1.0]),
        ([5, 1, 2, 6], [1.0, 0.0, 0.0]),
        ([0, 4, 7, 3], [-1.0, 0.0, 0.0]),
        ([7, 6, 2, 3], [0.0, 1.0, 0.0]),
        ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
    ];
    for (q, n) in quads {
        let v = |idx: usize, uv: [f32; 2]| GpuVertex { pos: [p[idx].x, p[idx].y, p[idx].z], normal: n, uv };
        m.push_quad(v(q[0], [0.0, 0.0]), v(q[1], [1.0, 0.0]), v(q[2], [1.0, 1.0]), v(q[3], [0.0, 1.0]));
    }
}

fn smooth_wedge() -> MeshData {
    let mut m = MeshData::new();
    let h = 0.5;
    let blf = Vec3::new(-h, -h, h);
    let brf = Vec3::new(h, -h, h);
    let blb = Vec3::new(-h, -h, -h);
    let brb = Vec3::new(h, -h, -h);
    let tlb = Vec3::new(-h, h, -h);
    let trb = Vec3::new(h, h, -h);
    let mut tri = |a: Vec3, b: Vec3, c: Vec3| {
        let n = b.sub(a).cross(c.sub(a)).normalized();
        let na = [n.x, n.y, n.z];
        m.push_tri(
            GpuVertex { pos: [a.x, a.y, a.z], normal: na, uv: [0.0, 0.0] },
            GpuVertex { pos: [b.x, b.y, b.z], normal: na, uv: [1.0, 0.0] },
            GpuVertex { pos: [c.x, c.y, c.z], normal: na, uv: [0.5, 1.0] },
        );
    };
    tri(blf, brf, trb);
    tri(blf, trb, tlb);
    tri(brb, blb, tlb);
    tri(brb, tlb, trb);
    tri(blb, blf, tlb);
    tri(brf, brb, trb);
    tri(blb, brb, brf);
    tri(blb, brf, blf);
    m
}

fn curved_arch(seg: usize) -> MeshData {
    let mut m = MeshData::new();
    // Twin pillars
    push_box_part(&mut m, Vec3::new(-0.38, -0.15, 0.0), Vec3::new(0.12, 0.35, 0.18));
    push_box_part(&mut m, Vec3::new(0.38, -0.15, 0.0), Vec3::new(0.12, 0.35, 0.18));
    // Curved semicircular arch ring
    let r_in = 0.26;
    let r_out = 0.50;
    let hz = 0.18;
    for i in 0..seg {
        let a0 = (i as f32 / seg as f32) * PI;
        let a1 = ((i + 1) as f32 / seg as f32) * PI;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let y0 = 0.18;
        let p_in0_f = Vec3::new(c0 * r_in, y0 + s0 * r_in, hz);
        let p_out0_f = Vec3::new(c0 * r_out, y0 + s0 * r_out, hz);
        let p_in1_f = Vec3::new(c1 * r_in, y0 + s1 * r_in, hz);
        let p_out1_f = Vec3::new(c1 * r_out, y0 + s1 * r_out, hz);
        let p_in0_b = Vec3::new(c0 * r_in, y0 + s0 * r_in, -hz);
        let p_out0_b = Vec3::new(c0 * r_out, y0 + s0 * r_out, -hz);
        let p_in1_b = Vec3::new(c1 * r_in, y0 + s1 * r_in, -hz);
        let p_out1_b = Vec3::new(c1 * r_out, y0 + s1 * r_out, -hz);
        let v = |p: Vec3, n: [f32; 3]| GpuVertex { pos: [p.x, p.y, p.z], normal: n, uv: [0.0, 0.0] };
        // Front / back / outer / inner faces
        m.push_quad(v(p_in0_f, [0.0, 0.0, 1.0]), v(p_out0_f, [0.0, 0.0, 1.0]), v(p_out1_f, [0.0, 0.0, 1.0]), v(p_in1_f, [0.0, 0.0, 1.0]));
        m.push_quad(v(p_out0_b, [0.0, 0.0, -1.0]), v(p_in0_b, [0.0, 0.0, -1.0]), v(p_in1_b, [0.0, 0.0, -1.0]), v(p_out1_b, [0.0, 0.0, -1.0]));
        let n_out0 = [c0, s0, 0.0];
        let n_out1 = [c1, s1, 0.0];
        m.push_quad(v(p_out0_b, n_out0), v(p_out1_b, n_out1), v(p_out1_f, n_out1), v(p_out0_f, n_out0));
        let n_in0 = [-c0, -s0, 0.0];
        let n_in1 = [-c1, -s1, 0.0];
        m.push_quad(v(p_in0_f, n_in0), v(p_in1_f, n_in1), v(p_in1_b, n_in1), v(p_in0_b, n_in0));
    }
    m
}

fn smooth_stairs(steps: usize) -> MeshData {
    let mut m = MeshData::new();
    let step_h = 1.0 / steps as f32;
    let step_d = 1.0 / steps as f32;
    for i in 0..steps {
        let h = step_h * (i + 1) as f32;
        let z = 0.5 - step_d * (i as f32 + 0.5);
        push_box_part(&mut m, Vec3::new(0.0, -0.5 + h * 0.5, z), Vec3::new(0.5, h * 0.5, step_d * 0.5));
    }
    m
}

/// High-poly sculpted pine tree (smooth round trunk + 5 overlapping scalloped drooping bough tiers).
fn sculpted_pine_tree(seg: usize) -> MeshData {
    let mut m = MeshData::new();
    // Smooth tapered trunk
    for i in 0..seg {
        let a0 = (i as f32 / seg as f32) * TAU;
        let a1 = ((i + 1) as f32 / seg as f32) * TAU;
        let rb = 0.09;
        let rt = 0.055;
        let b0 = Vec3::new(rb * a0.cos(), -0.5, rb * a0.sin());
        let b1 = Vec3::new(rb * a1.cos(), -0.5, rb * a1.sin());
        let t0 = Vec3::new(rt * a0.cos(), -0.15, rt * a0.sin());
        let t1 = Vec3::new(rt * a1.cos(), -0.15, rt * a1.sin());
        let n0 = [a0.cos(), 0.1, a0.sin()];
        let n1 = [a1.cos(), 0.1, a1.sin()];
        m.push_quad(
            GpuVertex { pos: [b0.x, b0.y, b0.z], normal: n0, uv: [0.0, 0.0] },
            GpuVertex { pos: [t0.x, t0.y, t0.z], normal: n0, uv: [0.0, 1.0] },
            GpuVertex { pos: [t1.x, t1.y, t1.z], normal: n1, uv: [1.0, 1.0] },
            GpuVertex { pos: [b1.x, b1.y, b1.z], normal: n1, uv: [1.0, 0.0] },
        );
    }

    // 5 lush scalloped foliage tiers
    let tiers = [
        (-0.26, 0.06, 0.46, 0.05),
        (-0.10, 0.20, 0.39, 0.045),
        (0.05, 0.33, 0.31, 0.04),
        (0.19, 0.44, 0.22, 0.03),
        (0.32, 0.54, 0.13, 0.015),
    ];
    for (ti, &(yb, yt, rad, droop)) in tiers.iter().enumerate() {
        let phase = ti as f32 * 0.7;
        for i in 0..seg {
            let a0 = (i as f32 / seg as f32) * TAU;
            let a1 = ((i + 1) as f32 / seg as f32) * TAU;
            let sc0 = 1.0 + 0.12 * (a0 * 6.0 + phase).sin();
            let sc1 = 1.0 + 0.12 * (a1 * 6.0 + phase).sin();
            let p0 = Vec3::new(rad * sc0 * a0.cos(), yb - droop * sc0, rad * sc0 * a0.sin());
            let p1 = Vec3::new(rad * sc1 * a1.cos(), yb - droop * sc1, rad * sc1 * a1.sin());
            let tip = Vec3::new(0.0, yt, 0.0);
            let n0 = Vec3::new(a0.cos(), 0.65, a0.sin()).normalized();
            let n1 = Vec3::new(a1.cos(), 0.65, a1.sin()).normalized();
            let nt = n0.add(n1).normalized();
            m.push_tri(
                GpuVertex { pos: [p0.x, p0.y, p0.z], normal: [n0.x, n0.y, n0.z], uv: [0.0, 0.0] },
                GpuVertex { pos: [tip.x, tip.y, tip.z], normal: [nt.x, nt.y, nt.z], uv: [0.5, 1.0] },
                GpuVertex { pos: [p1.x, p1.y, p1.z], normal: [n1.x, n1.y, n1.z], uv: [1.0, 0.0] },
            );
            // Underside cap so upward camera angles look solid
            m.push_tri(
                GpuVertex { pos: [p1.x, p1.y, p1.z], normal: [0.0, -1.0, 0.0], uv: [1.0, 0.0] },
                GpuVertex { pos: [0.0, yb, 0.0], normal: [0.0, -1.0, 0.0], uv: [0.5, 0.5] },
                GpuVertex { pos: [p0.x, p0.y, p0.z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0] },
            );
        }
    }
    m
}

/// High-poly displaced alpine boulder with smooth organic normals.
fn sculpted_rock(slices: usize, stacks: usize) -> MeshData {
    let mut m = uv_sphere(slices, stacks);
    for v in &mut m.vertices {
        let p = Vec3::new(v.pos[0], v.pos[1], v.pos[2]);
        let n1 = (p.x * 7.5).sin() * (p.y * 6.2).cos() * (p.z * 7.1).sin();
        let n2 = (p.x * 14.0 + p.z * 11.0).cos() * 0.35;
        let disp = 0.88 + 0.22 * (n1 + n2);
        v.pos = [p.x * disp * 1.15, p.y * disp * 0.78, p.z * disp];
    }
    recompute_smooth_normals(&mut m);
    m
}

fn smooth_terrain(subdiv: usize, seed: u64, amp: f32, scale: Vec3) -> MeshData {
    let mut m = MeshData::new();
    let sx = scale.x.abs().max(1.0);
    let sz = scale.z.abs().max(1.0);
    let sy = scale.y.abs().max(0.1);
    for iz in 0..=subdiv {
        let v = iz as f32 / subdiv as f32;
        let lz = v - 0.5;
        for ix in 0..=subdiv {
            let u = ix as f32 / subdiv as f32;
            let lx = u - 0.5;
            let wx = lx * sx;
            let wz = lz * sz;
            let h = sample_terrain_height(wx, wz, seed, amp);
            let eps = 0.2;
            let hx = sample_terrain_height(wx + eps, wz, seed, amp) - sample_terrain_height(wx - eps, wz, seed, amp);
            let hz = sample_terrain_height(wx, wz + eps, seed, amp) - sample_terrain_height(wx, wz - eps, seed, amp);
            let n = Vec3::new(-hx, 2.0 * eps, -hz).normalized();
            m.vertices.push(GpuVertex {
                pos: [lx, h / sy, lz],
                normal: [n.x, n.y, n.z],
                uv: [u, v],
            });
        }
    }
    let stride = (subdiv + 1) as u32;
    for iz in 0..subdiv as u32 {
        for ix in 0..subdiv as u32 {
            let i0 = iz * stride + ix;
            let i1 = i0 + 1;
            let i2 = i0 + stride + 1;
            let i3 = i0 + stride;
            m.indices.extend_from_slice(&[i0, i2, i1, i0, i3, i2]);
        }
    }
    m
}

fn recompute_smooth_normals(m: &mut MeshData) {
    let mut acc = vec![Vec3::ZERO; m.vertices.len()];
    for tri in m.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let a = Vec3::new(m.vertices[i0].pos[0], m.vertices[i0].pos[1], m.vertices[i0].pos[2]);
        let b = Vec3::new(m.vertices[i1].pos[0], m.vertices[i1].pos[1], m.vertices[i1].pos[2]);
        let c = Vec3::new(m.vertices[i2].pos[0], m.vertices[i2].pos[1], m.vertices[i2].pos[2]);
        let n = b.sub(a).cross(c.sub(a));
        acc[i0] = acc[i0].add(n);
        acc[i1] = acc[i1].add(n);
        acc[i2] = acc[i2].add(n);
    }
    for (v, n) in m.vertices.iter_mut().zip(acc.into_iter()) {
        let nn = n.normalized();
        v.normal = [nn.x, nn.y, nn.z];
    }
}
