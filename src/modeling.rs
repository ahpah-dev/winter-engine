//! Full-fledged pure-Rust 3D Modeling, Sculpting, Modifier, and Multi-Format Import/Export engine
//! (OBJ, Binary/ASCII STL, GLB/glTF 2.0).
use crate::math::Vec3;
use crate::mesh_gen::{GpuVertex, MeshData};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SculptBrush {
    Inflate,
    Carve,
    Smooth,
    Grab,
    Flatten,
    Pinch,
}

impl SculptBrush {
    pub const ALL: [Self; 6] = [
        Self::Inflate,
        Self::Carve,
        Self::Smooth,
        Self::Grab,
        Self::Flatten,
        Self::Pinch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Inflate => "Draw / Inflate",
            Self::Carve => "Carve / Crease",
            Self::Smooth => "Smooth",
            Self::Grab => "Grab",
            Self::Flatten => "Flatten",
            Self::Pinch => "Pinch",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EditableMesh {
    pub name: String,
    pub vertices: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub tris: Vec<[u32; 3]>,
    pub smooth_shading: bool,
    pub revision: u64,
}

impl EditableMesh {
    pub fn from_mesh_data(name: impl Into<String>, data: &MeshData) -> Self {
        let vertices: Vec<Vec3> = data.vertices.iter().map(|v| Vec3::new(v.pos[0], v.pos[1], v.pos[2])).collect();
        let normals: Vec<Vec3> = data.vertices.iter().map(|v| Vec3::new(v.normal[0], v.normal[1], v.normal[2])).collect();
        let uvs: Vec<[f32; 2]> = data.vertices.iter().map(|v| v.uv).collect();
        let tris: Vec<[u32; 3]> = data.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let mut m = Self {
            name: name.into(),
            vertices,
            normals,
            uvs,
            tris,
            smooth_shading: true,
            revision: 1,
        };
        m.weld_vertices(1e-4);
        m.recompute_normals();
        m
    }

    pub fn to_mesh_data(&self) -> MeshData {
        if self.smooth_shading {
            let vertices = self
                .vertices
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let n = self.normals.get(i).copied().unwrap_or(Vec3::UP);
                    let uv = self.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                    GpuVertex { pos: [p.x, p.y, p.z], normal: [n.x, n.y, n.z], uv }
                })
                .collect();
            let mut indices = Vec::with_capacity(self.tris.len() * 3);
            for t in &self.tris {
                indices.extend_from_slice(t);
            }
            MeshData { vertices, indices }
        } else {
            let mut vertices = Vec::with_capacity(self.tris.len() * 3);
            let mut indices = Vec::with_capacity(self.tris.len() * 3);
            for t in &self.tris {
                let (a, b, c) = (self.vertices[t[0] as usize], self.vertices[t[1] as usize], self.vertices[t[2] as usize]);
                let n = b.sub(a).cross(c.sub(a)).normalized();
                let na = [n.x, n.y, n.z];
                let base = vertices.len() as u32;
                vertices.push(GpuVertex { pos: [a.x, a.y, a.z], normal: na, uv: [0.0, 0.0] });
                vertices.push(GpuVertex { pos: [b.x, b.y, b.z], normal: na, uv: [1.0, 0.0] });
                vertices.push(GpuVertex { pos: [c.x, c.y, c.z], normal: na, uv: [0.5, 1.0] });
                indices.extend_from_slice(&[base, base + 1, base + 2]);
            }
            MeshData { vertices, indices }
        }
    }

    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn weld_vertices(&mut self, eps: f32) {
        let inv = 1.0 / eps.max(1e-6);
        let mut map: HashMap<(i64, i64, i64), u32> = HashMap::new();
        let mut new_verts = Vec::new();
        let mut new_uvs = Vec::new();
        let mut remap = Vec::with_capacity(self.vertices.len());
        for (i, p) in self.vertices.iter().enumerate() {
            let key = ((p.x * inv).round() as i64, (p.y * inv).round() as i64, (p.z * inv).round() as i64);
            let idx = *map.entry(key).or_insert_with(|| {
                let id = new_verts.len() as u32;
                new_verts.push(*p);
                new_uvs.push(self.uvs.get(i).copied().unwrap_or([0.0, 0.0]));
                id
            });
            remap.push(idx);
        }
        let mut new_tris = Vec::with_capacity(self.tris.len());
        for t in &self.tris {
            let a = remap[t[0] as usize];
            let b = remap[t[1] as usize];
            let c = remap[t[2] as usize];
            if a != b && b != c && c != a {
                new_tris.push([a, b, c]);
            }
        }
        self.vertices = new_verts;
        self.uvs = new_uvs;
        self.tris = new_tris;
        self.normals = vec![Vec3::UP; self.vertices.len()];
    }

    pub fn recompute_normals(&mut self) {
        let mut acc = vec![Vec3::ZERO; self.vertices.len()];
        for &[i0, i1, i2] in &self.tris {
            let (a, b, c) = (self.vertices[i0 as usize], self.vertices[i1 as usize], self.vertices[i2 as usize]);
            let n = b.sub(a).cross(c.sub(a));
            acc[i0 as usize] = acc[i0 as usize].add(n);
            acc[i1 as usize] = acc[i1 as usize].add(n);
            acc[i2 as usize] = acc[i2 as usize].add(n);
        }
        self.normals = acc
            .into_iter()
            .map(|n| {
                let l = n.len();
                if l > 1e-6 { n.scale(1.0 / l) } else { Vec3::UP }
            })
            .collect();
        self.touch();
    }

    pub fn normalize_and_center(&mut self) {
        if self.vertices.is_empty() {
            return;
        }
        let mut lo = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut hi = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for p in &self.vertices {
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            lo.z = lo.z.min(p.z);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
            hi.z = hi.z.max(p.z);
        }
        let center = lo.add(hi).scale(0.5);
        let max_dim = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z).max(1e-5);
        let scale = 1.6 / max_dim;
        for p in &mut self.vertices {
            *p = p.sub(center).scale(scale);
        }
        self.recompute_normals();
    }

    pub fn flip_normals(&mut self) {
        for t in &mut self.tris {
            t.swap(1, 2);
        }
        self.recompute_normals();
    }

    /// 1-to-4 midpoint subdivision with optional smooth vertex relaxation.
    pub fn subdivide(&mut self, smooth: bool) {
        if self.tris.len() > 24_000 {
            return; // Guard against accidental runaway subdivision
        }
        let mut edge_mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut new_tris = Vec::with_capacity(self.tris.len() * 4);

        let mut get_mid = |a: u32, b: u32, verts: &mut Vec<Vec3>, uvs: &mut Vec<[f32; 2]>| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            *edge_mid.entry(key).or_insert_with(|| {
                let idx = verts.len() as u32;
                let pa = verts[a as usize];
                let pb = verts[b as usize];
                verts.push(pa.add(pb).scale(0.5));
                let ua = uvs.get(a as usize).copied().unwrap_or([0.0, 0.0]);
                let ub = uvs.get(b as usize).copied().unwrap_or([0.0, 0.0]);
                uvs.push([(ua[0] + ub[0]) * 0.5, (ua[1] + ub[1]) * 0.5]);
                idx
            })
        };

        let old_tris = std::mem::take(&mut self.tris);
        for [a, b, c] in old_tris {
            let ab = get_mid(a, b, &mut self.vertices, &mut self.uvs);
            let bc = get_mid(b, c, &mut self.vertices, &mut self.uvs);
            let ca = get_mid(c, a, &mut self.vertices, &mut self.uvs);
            new_tris.push([a, ab, ca]);
            new_tris.push([ab, b, bc]);
            new_tris.push([ca, bc, c]);
            new_tris.push([ab, bc, ca]);
        }
        self.tris = new_tris;
        self.normals.resize(self.vertices.len(), Vec3::UP);
        if smooth {
            self.laplacian_smooth(1, 0.35);
        } else {
            self.recompute_normals();
        }
    }

    pub fn laplacian_smooth(&mut self, iterations: usize, factor: f32) {
        let n = self.vertices.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &[a, b, c] in &self.tris {
            let (a, b, c) = (a as usize, b as usize, c as usize);
            adj[a].push(b);
            adj[a].push(c);
            adj[b].push(a);
            adj[b].push(c);
            adj[c].push(a);
            adj[c].push(b);
        }
        for _ in 0..iterations {
            let prev = self.vertices.clone();
            for i in 0..n {
                if adj[i].is_empty() {
                    continue;
                }
                let mut sum = Vec3::ZERO;
                for &nb in &adj[i] {
                    sum = sum.add(prev[nb]);
                }
                let avg = sum.scale(1.0 / adj[i].len() as f32);
                self.vertices[i] = prev[i].lerp(avg, factor.clamp(0.0, 1.0));
            }
        }
        self.recompute_normals();
    }

    /// Extrude selected faces outward along their average normal and bridge boundary side walls.
    pub fn extrude_faces(&mut self, faces: &[usize], dist: f32) -> Vec<usize> {
        let valid: Vec<usize> = faces.iter().copied().filter(|&f| f < self.tris.len()).collect();
        if valid.is_empty() {
            return Vec::new();
        }
        let face_set: HashSet<usize> = valid.iter().copied().collect();

        // Compute average normal of selected region
        let mut avg_n = Vec3::ZERO;
        let mut directed_edges: HashSet<(u32, u32)> = HashSet::new();
        let mut v_remap: HashMap<u32, u32> = HashMap::new();
        for &fi in &valid {
            let [a, b, c] = self.tris[fi];
            let n = self.vertices[b as usize]
                .sub(self.vertices[a as usize])
                .cross(self.vertices[c as usize].sub(self.vertices[a as usize]));
            avg_n = avg_n.add(n);
            directed_edges.insert((a, b));
            directed_edges.insert((b, c));
            directed_edges.insert((c, a));
        }
        let dir = avg_n.normalized();
        let offset = if dir.len() > 1e-5 { dir.scale(dist) } else { Vec3::new(0.0, dist, 0.0) };

        // Clone vertices used by selected faces
        for &fi in &valid {
            for vi in self.tris[fi] {
                v_remap.entry(vi).or_insert_with(|| {
                    let nid = self.vertices.len() as u32;
                    let p = self.vertices[vi as usize].add(offset);
                    self.vertices.push(p);
                    self.uvs.push(self.uvs.get(vi as usize).copied().unwrap_or([0.0, 0.0]));
                    self.normals.push(Vec3::UP);
                    nid
                });
            }
        }

        // Update selected faces to use extruded vertices
        for &fi in &valid {
            let [a, b, c] = self.tris[fi];
            self.tris[fi] = [v_remap[&a], v_remap[&b], v_remap[&c]];
        }

        // Stitch boundary edges (edges whose reverse is not also in the selected region)
        for &(u, v) in &directed_edges {
            if !directed_edges.contains(&(v, u)) {
                let u2 = v_remap[&u];
                let v2 = v_remap[&v];
                self.tris.push([u, v, v2]);
                self.tris.push([u, v2, u2]);
            }
        }
        let _ = face_set;
        self.recompute_normals();
        valid
    }

    /// Inset each selected face inward toward its centroid.
    pub fn inset_faces(&mut self, faces: &[usize], amount: f32) -> Vec<usize> {
        let amt = amount.clamp(0.05, 0.85);
        let valid: Vec<usize> = faces.iter().copied().filter(|&f| f < self.tris.len()).collect();
        let mut new_sel = Vec::new();
        for fi in valid {
            let [a, b, c] = self.tris[fi];
            let (pa, pb, pc) = (self.vertices[a as usize], self.vertices[b as usize], self.vertices[c as usize]);
            let center = pa.add(pb).add(pc).scale(1.0 / 3.0);
            let na = self.vertices.len() as u32;
            self.vertices.push(pa.lerp(center, amt));
            self.uvs.push([0.0, 0.0]);
            self.normals.push(Vec3::UP);
            let nb = self.vertices.len() as u32;
            self.vertices.push(pb.lerp(center, amt));
            self.uvs.push([1.0, 0.0]);
            self.normals.push(Vec3::UP);
            let nc = self.vertices.len() as u32;
            self.vertices.push(pc.lerp(center, amt));
            self.uvs.push([0.5, 1.0]);
            self.normals.push(Vec3::UP);

            self.tris[fi] = [na, nb, nc];
            new_sel.push(fi);
            for (o0, o1, i0, i1) in [(a, b, na, nb), (b, c, nb, nc), (c, a, nc, na)] {
                self.tris.push([o0, o1, i1]);
                self.tris.push([o0, i1, i0]);
            }
        }
        self.recompute_normals();
        new_sel
    }

    /// Mirror geometry across X (0), Y (1), or Z (2) axis.
    pub fn mirror_axis(&mut self, axis: usize) {
        let orig_v_len = self.vertices.len() as u32;
        for i in 0..orig_v_len as usize {
            let mut p = self.vertices[i];
            match axis {
                0 => p.x = -p.x,
                1 => p.y = -p.y,
                _ => p.z = -p.z,
            }
            self.vertices.push(p);
            self.uvs.push(self.uvs.get(i).copied().unwrap_or([0.0, 0.0]));
            self.normals.push(Vec3::UP);
        }
        let orig_t_len = self.tris.len();
        for i in 0..orig_t_len {
            let [a, b, c] = self.tris[i];
            // Reverse winding so mirrored normals point outward
            self.tris.push([a + orig_v_len, c + orig_v_len, b + orig_v_len]);
        }
        self.weld_vertices(1e-4);
        self.recompute_normals();
    }

    pub fn apply_twist(&mut self, angle_deg: f32) {
        let rad = angle_deg.to_radians();
        for p in &mut self.vertices {
            let a = p.y * rad;
            let (s, c) = a.sin_cos();
            let nx = p.x * c - p.z * s;
            let nz = p.x * s + p.z * c;
            p.x = nx;
            p.z = nz;
        }
        self.recompute_normals();
    }

    pub fn apply_taper(&mut self, amount: f32) {
        for p in &mut self.vertices {
            let f = (1.0 - p.y * amount).clamp(0.15, 3.0);
            p.x *= f;
            p.z *= f;
        }
        self.recompute_normals();
    }

    pub fn apply_noise(&mut self, amp: f32, freq: f32, seed: u64) {
        let s = (seed % 997) as f32 * 0.37;
        for i in 0..self.vertices.len() {
            let p = self.vertices[i];
            let n = self.normals[i];
            let d = (p.x * freq + s).sin() * (p.y * freq - s).cos() * (p.z * freq + s * 0.5).sin();
            self.vertices[i] = p.add(n.scale(d * amp));
        }
        self.recompute_normals();
    }

    /// Möller–Trumbore ray-triangle hit test on local mesh space.
    pub fn raycast_surface(&self, orig: Vec3, dir: Vec3) -> Option<(Vec3, Vec3, usize)> {
        let d = dir.normalized();
        let mut best_t = f32::INFINITY;
        let mut hit = None;
        for (fi, &[i0, i1, i2]) in self.tris.iter().enumerate() {
            let v0 = self.vertices[i0 as usize];
            let v1 = self.vertices[i1 as usize];
            let v2 = self.vertices[i2 as usize];
            let e1 = v1.sub(v0);
            let e2 = v2.sub(v0);
            let h = d.cross(e2);
            let a = e1.dot(h);
            if a.abs() < 1e-6 {
                continue;
            }
            let f = 1.0 / a;
            let s = orig.sub(v0);
            let u = f * s.dot(h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = f * d.dot(q);
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = f * e2.dot(q);
            if t > 0.01 && t < best_t {
                best_t = t;
                let hp = orig.add(d.scale(t));
                let mut fn_ = e1.cross(e2).normalized();
                if fn_.dot(d) > 0.0 {
                    fn_ = fn_.scale(-1.0);
                }
                hit = Some((hp, fn_, fi));
            }
        }
        hit
    }

    /// Interactive 3D Sculpt Brush stroke with smooth falloff and optional X-symmetry.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_sculpt_brush(
        &mut self,
        hit_pos: Vec3,
        hit_normal: Vec3,
        drag_world: Vec3,
        brush: SculptBrush,
        radius: f32,
        strength: f32,
        symmetry_x: bool,
    ) {
        let centers = if symmetry_x {
            vec![
                (hit_pos, hit_normal, drag_world),
                (
                    Vec3::new(-hit_pos.x, hit_pos.y, hit_pos.z),
                    Vec3::new(-hit_normal.x, hit_normal.y, hit_normal.z),
                    Vec3::new(-drag_world.x, drag_world.y, drag_world.z),
                ),
            ]
        } else {
            vec![(hit_pos, hit_normal, drag_world)]
        };

        let r = radius.max(0.05);
        let prev = self.vertices.clone();
        for (center, cnorm, cdrag) in centers {
            // Collect affected vertices for Smooth/Flatten
            let mut affected = Vec::new();
            for (i, p) in prev.iter().enumerate() {
                let d = p.dist(center);
                if d < r {
                    let t = 1.0 - d / r;
                    let w = t * t * (3.0 - 2.0 * t);
                    affected.push((i, w));
                }
            }
            if affected.is_empty() {
                continue;
            }
            let mut avg_p = Vec3::ZERO;
            if matches!(brush, SculptBrush::Smooth | SculptBrush::Flatten) {
                for &(i, _) in &affected {
                    avg_p = avg_p.add(prev[i]);
                }
                avg_p = avg_p.scale(1.0 / affected.len() as f32);
            }

            for (i, w) in affected {
                let f = w * strength;
                match brush {
                    SculptBrush::Inflate => {
                        self.vertices[i] = self.vertices[i].add(self.normals[i].scale(f * 0.08));
                    }
                    SculptBrush::Carve => {
                        self.vertices[i] = self.vertices[i].sub(self.normals[i].scale(f * 0.08));
                    }
                    SculptBrush::Smooth => {
                        self.vertices[i] = self.vertices[i].lerp(avg_p, (f * 0.35).clamp(0.0, 0.8));
                    }
                    SculptBrush::Grab => {
                        self.vertices[i] = self.vertices[i].add(cdrag.scale(f));
                    }
                    SculptBrush::Flatten => {
                        let diff = self.vertices[i].sub(avg_p);
                        let proj = cnorm.scale(diff.dot(cnorm));
                        self.vertices[i] = self.vertices[i].sub(proj.scale((f * 0.45).clamp(0.0, 0.9)));
                    }
                    SculptBrush::Pinch => {
                        let to_c = center.sub(self.vertices[i]);
                        self.vertices[i] = self.vertices[i].add(to_c.scale((f * 0.16).clamp(0.0, 0.5)));
                    }
                }
            }
        }
        self.recompute_normals();
    }

    pub fn to_obj_string(&self) -> String {
        let mut out = format!("# Exported by Winter Engine 3D Modeling Studio\no {}\n", self.name);
        for p in &self.vertices {
            out.push_str(&format!("v {:.5} {:.5} {:.5}\n", p.x, p.y, p.z));
        }
        for n in &self.normals {
            out.push_str(&format!("vn {:.5} {:.5} {:.5}\n", n.x, n.y, n.z));
        }
        for &[a, b, c] in &self.tris {
            out.push_str(&format!("f {}//{} {}//{} {}//{}\n", a + 1, a + 1, b + 1, b + 1, c + 1, c + 1));
        }
        out
    }

    pub fn to_stl_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(84 + self.tris.len() * 50);
        let mut header = [0u8; 80];
        let tag = b"Winter Engine Binary STL";
        header[..tag.len()].copy_from_slice(tag);
        out.extend_from_slice(&header);
        out.extend_from_slice(&(self.tris.len() as u32).to_le_bytes());
        for &[a, b, c] in &self.tris {
            let va = self.vertices[a as usize];
            let vb = self.vertices[b as usize];
            let vc = self.vertices[c as usize];
            let n = vb.sub(va).cross(vc.sub(va)).normalized();
            for v in [n, va, vb, vc] {
                out.extend_from_slice(&v.x.to_le_bytes());
                out.extend_from_slice(&v.y.to_le_bytes());
                out.extend_from_slice(&v.z.to_le_bytes());
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
        out
    }
}

/// Multi-format 3D model importer: Wavefront `.obj`, Binary/ASCII `.stl`, and `.glb` / `.gltf` 2.0!
pub fn import_3d_file(path: &Path) -> Result<EditableMesh, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ImportedModel")
        .to_string();

    let mut mesh = match ext.as_str() {
        "obj" => {
            let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            parse_obj(&name, &src)?
        }
        "stl" => {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            parse_stl(&name, &bytes)?
        }
        "glb" => {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            parse_glb(&name, &bytes)?
        }
        "gltf" => {
            let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
            parse_gltf_json(&name, &src, base_dir, None)?
        }
        other => return Err(format!("Unsupported 3D format `.{other}` (supported: .obj, .stl, .glb, .gltf)")),
    };
    mesh.normalize_and_center();
    Ok(mesh)
}

pub fn parse_obj(name: &str, src: &str) -> Result<EditableMesh, String> {
    let mut vertices = Vec::new();
    let mut tris = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("v ") {
            let nums: Vec<f32> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if nums.len() >= 3 {
                vertices.push(Vec3::new(nums[0], nums[1], nums[2]));
            }
        } else if let Some(rest) = t.strip_prefix("f ") {
            let idxs: Vec<u32> = rest
                .split_whitespace()
                .filter_map(|tok| tok.split('/').next()?.parse::<isize>().ok())
                .filter_map(|i| {
                    if i > 0 {
                        Some((i - 1) as u32)
                    } else if i < 0 {
                        (vertices.len() as isize + i).try_into().ok()
                    } else {
                        None
                    }
                })
                .collect();
            if idxs.len() >= 3 {
                for k in 1..(idxs.len() - 1) {
                    tris.push([idxs[0], idxs[k], idxs[k + 1]]);
                }
            }
        }
    }
    if vertices.is_empty() || tris.is_empty() {
        return Err("OBJ file contains no valid triangles".into());
    }
    let uvs = vec![[0.0, 0.0]; vertices.len()];
    let normals = vec![Vec3::UP; vertices.len()];
    let mut m = EditableMesh { name: name.into(), vertices, normals, uvs, tris, smooth_shading: true, revision: 1 };
    m.recompute_normals();
    Ok(m)
}

pub fn parse_stl(name: &str, bytes: &[u8]) -> Result<EditableMesh, String> {
    // Check binary STL: 80-byte header + 4-byte tri count + count * 50 bytes
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if bytes.len() == 84 + count * 50 && count > 0 {
            let mut vertices = Vec::with_capacity(count * 3);
            let mut tris = Vec::with_capacity(count);
            for i in 0..count {
                let off = 84 + i * 50 + 12; // skip 12-byte normal
                let read_v = |o: usize| -> Vec3 {
                    let x = f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
                    let y = f32::from_le_bytes(bytes[o + 4..o + 8].try_into().unwrap());
                    let z = f32::from_le_bytes(bytes[o + 8..o + 12].try_into().unwrap());
                    Vec3::new(x, y, z)
                };
                let base = vertices.len() as u32;
                vertices.push(read_v(off));
                vertices.push(read_v(off + 12));
                vertices.push(read_v(off + 24));
                tris.push([base, base + 1, base + 2]);
            }
            let uvs = vec![[0.0, 0.0]; vertices.len()];
            let normals = vec![Vec3::UP; vertices.len()];
            let mut m = EditableMesh { name: name.into(), vertices, normals, uvs, tris, smooth_shading: true, revision: 1 };
            m.weld_vertices(1e-4);
            m.recompute_normals();
            return Ok(m);
        }
    }

    // Fallback: ASCII STL
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid STL file")?;
    let mut vertices = Vec::new();
    let mut tris = Vec::new();
    let mut cur = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("vertex ") {
            let nums: Vec<f32> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if nums.len() >= 3 {
                cur.push(Vec3::new(nums[0], nums[1], nums[2]));
                if cur.len() == 3 {
                    let base = vertices.len() as u32;
                    vertices.extend_from_slice(&cur);
                    tris.push([base, base + 1, base + 2]);
                    cur.clear();
                }
            }
        }
    }
    if tris.is_empty() {
        return Err("STL file contains no triangles".into());
    }
    let uvs = vec![[0.0, 0.0]; vertices.len()];
    let normals = vec![Vec3::UP; vertices.len()];
    let mut m = EditableMesh { name: name.into(), vertices, normals, uvs, tris, smooth_shading: true, revision: 1 };
    m.weld_vertices(1e-4);
    m.recompute_normals();
    Ok(m)
}

pub fn parse_glb(name: &str, bytes: &[u8]) -> Result<EditableMesh, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("Invalid GLB header (missing `glTF` magic)".into());
    }
    let mut offset = 12usize;
    let mut json_str = None;
    let mut bin_chunk: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let chunk_len = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        offset += 8;
        if offset + chunk_len > bytes.len() {
            break;
        }
        let slice = &bytes[offset..offset + chunk_len];
        if chunk_type == b"JSON" {
            json_str = std::str::from_utf8(slice).ok().map(str::to_string);
        } else if chunk_type == b"BIN\0" {
            bin_chunk = Some(slice);
        }
        offset += chunk_len;
    }
    let json = json_str.ok_or("GLB missing JSON chunk")?;
    parse_gltf_json(name, &json, Path::new("."), bin_chunk)
}

fn parse_gltf_json(name: &str, json_src: &str, base_dir: &Path, embedded_bin: Option<&[u8]>) -> Result<EditableMesh, String> {
    let root: serde_json::Value = serde_json::from_str(json_src).map_err(|e| format!("Invalid glTF JSON: {e}"))?;
    let buffers_val = root.get("buffers").and_then(|v| v.as_array()).ok_or("glTF has no buffers")?;
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    for (idx, b) in buffers_val.iter().enumerate() {
        if idx == 0 && b.get("uri").is_none() {
            buffers.push(embedded_bin.ok_or("GLB missing BIN buffer")?.to_vec());
        } else if let Some(uri) = b.get("uri").and_then(|v| v.as_str()) {
            if let Some((_, b64)) = uri.split_once("base64,") {
                buffers.push(decode_base64(b64)?);
            } else {
                let p = base_dir.join(uri);
                buffers.push(std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?);
            }
        }
    }

    let views = root.get("bufferViews").and_then(|v| v.as_array()).ok_or("glTF missing bufferViews")?;
    let accessors = root.get("accessors").and_then(|v| v.as_array()).ok_or("glTF missing accessors")?;
    let meshes = root.get("meshes").and_then(|v| v.as_array()).ok_or("glTF has no meshes")?;

    let mut vertices = Vec::new();
    let mut tris = Vec::new();

    for mesh in meshes {
        let Some(prims) = mesh.get("primitives").and_then(|v| v.as_array()) else { continue };
        for prim in prims {
            let Some(pos_acc_idx) = prim.get("attributes").and_then(|a| a.get("POSITION")).and_then(|v| v.as_u64()) else {
                continue;
            };
            let pos_acc = accessors.get(pos_acc_idx as usize).ok_or("invalid POSITION accessor")?;
            let pos_count = pos_acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let pos_bv = views.get(pos_acc.get("bufferView").and_then(|v| v.as_u64()).unwrap_or(0) as usize).ok_or("invalid bufferView")?;
            let buf_idx = pos_bv.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let buf = buffers.get(buf_idx).ok_or("missing glTF buffer")?;
            let byte_off = pos_bv.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
                + pos_acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let stride = pos_bv.get("byteStride").and_then(|v| v.as_u64()).unwrap_or(12) as usize;

            let base_v = vertices.len() as u32;
            for i in 0..pos_count {
                let o = byte_off + i * stride;
                if o + 12 > buf.len() {
                    break;
                }
                let x = f32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let y = f32::from_le_bytes(buf[o + 4..o + 8].try_into().unwrap());
                let z = f32::from_le_bytes(buf[o + 8..o + 12].try_into().unwrap());
                vertices.push(Vec3::new(x, y, z));
            }

            if let Some(idx_acc_i) = prim.get("indices").and_then(|v| v.as_u64()) {
                let idx_acc = accessors.get(idx_acc_i as usize).ok_or("invalid indices accessor")?;
                let idx_count = idx_acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let comp = idx_acc.get("componentType").and_then(|v| v.as_u64()).unwrap_or(5123);
                let idx_bv = views.get(idx_acc.get("bufferView").and_then(|v| v.as_u64()).unwrap_or(0) as usize).ok_or("invalid idx bufferView")?;
                let ibuf = buffers.get(idx_bv.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize).ok_or("missing idx buffer")?;
                let ioff = idx_bv.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
                    + idx_acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let mut idxs = Vec::with_capacity(idx_count);
                for i in 0..idx_count {
                    match comp {
                        5121 if ioff + i < ibuf.len() => idxs.push(ibuf[ioff + i] as u32),
                        5123 if ioff + i * 2 + 2 <= ibuf.len() => {
                            idxs.push(u16::from_le_bytes(ibuf[ioff + i * 2..ioff + i * 2 + 2].try_into().unwrap()) as u32)
                        }
                        5125 if ioff + i * 4 + 4 <= ibuf.len() => {
                            idxs.push(u32::from_le_bytes(ibuf[ioff + i * 4..ioff + i * 4 + 4].try_into().unwrap()))
                        }
                        _ => {}
                    }
                }
                for c in idxs.chunks_exact(3) {
                    tris.push([base_v + c[0], base_v + c[1], base_v + c[2]]);
                }
            } else {
                for i in (0..pos_count).step_by(3) {
                    if i + 2 < pos_count {
                        tris.push([base_v + i as u32, base_v + i as u32 + 1, base_v + i as u32 + 2]);
                    }
                }
            }
        }
    }

    if tris.is_empty() {
        return Err("glTF/GLB contains no triangle primitives".into());
    }
    let uvs = vec![[0.0, 0.0]; vertices.len()];
    let normals = vec![Vec3::UP; vertices.len()];
    let mut m = EditableMesh { name: name.into(), vertices, normals, uvs, tris, smooth_shading: true, revision: 1 };
    m.recompute_normals();
    Ok(m)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err("Invalid base64 in glTF buffer".into()),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}
