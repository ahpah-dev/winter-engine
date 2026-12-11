// Winter Engine GPU Pipeline (WGSL):
// - 2048x2048 Hardware Shadow Map (PCF 3x3)
// - Procedural Atmospheric Sky + Sun Disc + Starfield
// - High-Poly Cook-Torrance GGX PBR + Point Lights + Procedural Patterns + Terrain + ACES
// - Analytical fwidth() Infinite Anti-Aliased Ground Grid
// - Fullscreen Viewport Blit into egui

struct PointLight {
    pos_range: vec4<f32>,      // xyz = pos, w = range
    col_intensity: vec4<f32>,  // rgb = color, w = intensity
};

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    cam_pos_time: vec4<f32>,       // xyz = cam_pos, w = time
    sun_dir_intensity: vec4<f32>,  // xyz = dir (toward light), w = intensity
    sun_color_flags: vec4<f32>,    // rgb = sun color, w = flags bitmask
    sky_top_amb: vec4<f32>,        // rgb = sky_top, w = ambient_strength
    sky_bottom_fog: vec4<f32>,     // rgb = sky_bottom, w = fog_density
    fog_color_floor: vec4<f32>,    // rgb = fog_color, w = floor_y
    ambient_color_cnt: vec4<f32>,  // rgb = ambient_color, w = point_light_count
    point_lights: array<PointLight, 6>,
};

struct ObjectUniforms {
    model: mat4x4<f32>,
    color: vec4<f32>,
    secondary_color: vec4<f32>,
    // x = metallic, y = roughness, z = emissive, w = flags (pattern + terrain + unlit + selected)
    pbr: vec4<f32>,
    // x = terrain_base_y, y = terrain_height, z = selected (0/1), w = unused
    extra: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

@group(1) @binding(0) var<uniform> obj: ObjectUniforms;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

// ---------------- 1. Shadow Depth Pass ----------------
@vertex
fn vs_shadow(v: VertexIn) -> @builtin(position) vec4<f32> {
    let world = obj.model * vec4<f32>(v.pos, 1.0);
    return frame.light_view_proj * world;
}

// ---------------- 2. Procedural Sky Pass ----------------
struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) idx: u32) -> SkyOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: SkyOut;
    out.ndc = pts[idx];
    out.pos = vec4<f32>(pts[idx], 0.9999, 1.0);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let near_p = frame.inv_view_proj * vec4<f32>(in.ndc, 0.0, 1.0);
    let far_p = frame.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let ray = normalize(far_p.xyz / far_p.w - near_p.xyz / near_p.w);

    let up = clamp(ray.y * 0.5 + 0.5, 0.0, 1.0);
    let horizon = pow(1.0 - abs(ray.y), 4.0);
    var col = mix(frame.sky_bottom_fog.rgb, frame.sky_top_amb.rgb, pow(clamp(ray.y, 0.0, 1.0), 0.65));
    col = mix(col, frame.sky_bottom_fog.rgb * 1.22, horizon * 0.45);

    // Solar disc & Mie scattering corona
    let sun_dir = normalize(frame.sun_dir_intensity.xyz);
    let sun_dot = max(dot(ray, sun_dir), 0.0);
    col += frame.sun_color_flags.rgb * pow(sun_dot, 16.0) * 0.24;
    col += frame.sun_color_flags.rgb * smoothstep(0.9978, 0.9994, sun_dot) * 1.4;

    // Subtle crisp starfield when dark sky & stars flag enabled
    let flags = u32(frame.sun_color_flags.w + 0.5);
    let show_stars = (flags & 4u) != 0u;
    if show_stars && ray.y > 0.04 {
        let cell = floor(ray.xz / max(ray.y, 0.12) * 38.0);
        let h = hash21(cell);
        if h > 0.992 {
            let twinkle = 0.65 + 0.35 * sin(frame.cam_pos_time.w * 2.5 + h * 120.0);
            col += vec3<f32>(0.85, 0.93, 1.0) * smoothstep(0.04, 0.35, ray.y) * twinkle * 0.75;
        }
    }

    let _u = up;
    return vec4<f32>(col, 1.0);
}

// ---------------- 3. Cook-Torrance GGX PBR Pass ----------------
struct PbrOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) light_pos: vec4<f32>,
};

@vertex
fn vs_pbr(v: VertexIn) -> PbrOut {
    let world = obj.model * vec4<f32>(v.pos, 1.0);
    // Normal matrix via upper-left 3x3 (handles non-uniform scale via inverse-approx or direct normalize)
    let m0 = obj.model[0].xyz;
    let m1 = obj.model[1].xyz;
    let m2 = obj.model[2].xyz;
    let sx = max(dot(m0, m0), 1e-6);
    let sy = max(dot(m1, m1), 1e-6);
    let sz = max(dot(m2, m2), 1e-6);
    let wn = normalize(m0 * (v.normal.x / sx) + m1 * (v.normal.y / sy) + m2 * (v.normal.z / sz));

    var out: PbrOut;
    out.clip_pos = frame.view_proj * world;
    out.world_pos = world.xyz;
    out.world_normal = wn;
    out.uv = v.uv;
    out.light_pos = frame.light_view_proj * world;
    return out;
}

fn sample_shadow_pcf(light_pos: vec4<f32>, ndotl: f32) -> f32 {
    let proj = light_pos.xyz / max(light_pos.w, 0.0001);
    let raw_uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    let in_bounds = raw_uv.x >= 0.002 && raw_uv.x <= 0.998 && raw_uv.y >= 0.002 && raw_uv.y <= 0.998 && proj.z >= 0.0 && proj.z <= 1.0;
    let uv = clamp(raw_uv, vec2<f32>(0.002), vec2<f32>(0.998));
    let bias = max(0.0018 * (1.0 - ndotl), 0.0007);
    let cmp_z = clamp(proj.z - bias, 0.0, 1.0);
    let texel = 1.0 / 2048.0;
    var sum = 0.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            sum += textureSampleCompare(
                shadow_map,
                shadow_sampler,
                uv + vec2<f32>(f32(dx), f32(dy)) * texel * 1.35,
                cmp_z,
            );
        }
    }
    let sh = 0.28 + 0.72 * (sum / 9.0);
    return select(1.0, sh, in_bounds);
}

fn distribution_ggx(ndoth: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
    return a2 / max(3.14159265 * denom * denom, 0.0001);
}

fn geometry_schlick(ndotv: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return ndotv / max(ndotv * (1.0 - k) + k, 0.0001);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn eval_albedo(wpos: vec3<f32>, obj_flags: u32) -> vec3<f32> {
    let base = obj.color.rgb;
    let sec = obj.secondary_color.rgb;
    let coord = wpos.xz * 0.5;
    let grid_fw = max(fwidth(coord), vec2<f32>(0.001));
    let is_terrain = (obj_flags & 16u) != 0u;
    if is_terrain {
        let h_norm = clamp((wpos.y - obj.extra.x) / max(obj.extra.y, 0.5) * 0.5 + 0.5, 0.0, 1.0);
        let rock = vec3<f32>(0.21, 0.27, 0.37);
        let ice = vec3<f32>(0.42, 0.62, 0.78);
        let low = mix(rock, ice, smoothstep(0.25, 0.55, h_norm));
        return mix(low, base, smoothstep(0.45, 0.78, h_norm));
    }

    let pat = obj_flags & 7u;
    if pat == 1u {
        // Checker
        let c = floor(wpos.x * 0.5) + floor(wpos.z * 0.5);
        let m = abs(c - 2.0 * floor(c * 0.5));
        return mix(base, sec, m);
    } else if pat == 2u {
        // Analytical fwidth anti-aliased grid
        let g = abs(fract(coord - 0.5) - 0.5) / grid_fw;
        let line = 1.0 - min(min(g.x, g.y), 1.0);
        return mix(base, sec, line * 0.78);
    } else if pat == 3u {
        let s = smoothstep(-0.08, 0.08, sin((wpos.x + wpos.z) * 1.4));
        return mix(sec, base, s);
    } else if pat == 4u {
        let r = sin(wpos.x * 1.2) * cos(wpos.z * 1.2) * 0.5 + 0.5;
        let r2 = sin(wpos.x * 3.1 - wpos.z * 2.7) * 0.5 + 0.5;
        return mix(base, sec, (r * 0.65 + r2 * 0.35) * 0.42);
    }
    return base;
}

@fragment
fn fs_pbr(in: PbrOut) -> @location(0) vec4<f32> {
    let flags = u32(frame.sun_color_flags.w + 0.5);
    let obj_flags = u32(obj.pbr.w + 0.5);
    let unlit = (obj_flags & 32u) != 0u;
    let shadows_on = (flags & 1u) != 0u;
    let aces_on = (flags & 2u) != 0u;

    let albedo = eval_albedo(in.world_pos, obj_flags);
    let n = normalize(in.world_normal);
    let v = normalize(frame.cam_pos_time.xyz - in.world_pos);
    let ndotv = max(dot(n, v), 0.001);

    let metallic = clamp(obj.pbr.x, 0.0, 1.0);
    let roughness = clamp(obj.pbr.y, 0.06, 1.0);
    let emissive = max(obj.pbr.z, 0.0);
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    // Directional Sun PBR + 2048x2048 Hardware PCF Shadow (always uniform control flow)
    let l = normalize(frame.sun_dir_intensity.xyz);
    let h = normalize(v + l);
    let ndotl = max(dot(n, l), 0.0);
    let ndoth = max(dot(n, h), 0.0);
    let hdotv = max(dot(h, v), 0.0);

    let d_term = distribution_ggx(ndoth, roughness);
    let g_term = geometry_schlick(ndotv, roughness) * geometry_schlick(ndotl, roughness);
    let f_term = fresnel_schlick(hdotv, f0);
    let spec = (d_term * g_term * f_term) / max(4.0 * ndotv * ndotl, 0.001);
    let kd = (vec3<f32>(1.0) - f_term) * (1.0 - metallic);

    let sampled_sh = sample_shadow_pcf(in.light_pos, ndotl);
    let sh = select(1.0, sampled_sh, shadows_on);
    if unlit {
        return vec4<f32>(albedo, obj.color.a);
    }
    let radiance = frame.sun_color_flags.rgb * frame.sun_dir_intensity.w * sh;
    var lo = (kd * albedo / 3.14159265 + spec) * radiance * ndotl;

    // Dynamic Point Lights
    let pcount = min(u32(frame.ambient_color_cnt.w + 0.5), 6u);
    for (var i = 0u; i < pcount; i = i + 1u) {
        let pl = frame.point_lights[i];
        let to_l = pl.pos_range.xyz - in.world_pos;
        let dist = length(to_l);
        let range = max(pl.pos_range.w, 0.5);
        if dist < range {
            let pl_dir = to_l / max(dist, 0.001);
            let att = pow(clamp(1.0 - dist / range, 0.0, 1.0), 2.0);
            let ph = normalize(v + pl_dir);
            let p_ndotl = max(dot(n, pl_dir), 0.0);
            let p_spec = distribution_ggx(max(dot(n, ph), 0.0), roughness)
                * geometry_schlick(ndotv, roughness)
                * geometry_schlick(p_ndotl, roughness)
                * fresnel_schlick(max(dot(ph, v), 0.0), f0)
                / max(4.0 * ndotv * p_ndotl, 0.001);
            lo += (kd * albedo / 3.14159265 + p_spec) * pl.col_intensity.rgb * pl.col_intensity.w * att * p_ndotl;
        }
    }

    // Hemisphere Sky/Ground Ambient + Fresnel Frost Rim
    let hemi = n.y * 0.5 + 0.5;
    let ground_col = frame.fog_color_floor.rgb * 0.55;
    let sky_col = frame.ambient_color_cnt.rgb;
    let ambient = mix(ground_col, sky_col, hemi) * albedo * frame.sky_top_amb.w * 1.15;
    let rim = pow(1.0 - ndotv, 3.5) * frame.ambient_color_cnt.rgb * 0.18;

    var color = ambient + lo + rim + albedo * emissive;

    // Selection subtle frost outline glow
    if obj.extra.z > 0.5 {
        color += vec3<f32>(0.22, 0.74, 0.97) * pow(1.0 - ndotv, 2.2) * 0.55;
    }

    // Distance Atmospheric Fog
    let cam_dist = length(frame.cam_pos_time.xyz - in.world_pos);
    let fog = clamp(1.0 - exp(-cam_dist * frame.sky_bottom_fog.w), 0.0, 0.75);
    color = mix(color, frame.fog_color_floor.rgb, fog);

    if aces_on {
        color = aces_filmic(color);
    } else {
        color = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
    }

    // Linear -> sRGB display curve
    color = pow(color, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(color, obj.color.a);
}

// ---------------- 4. Analytical Infinite Ground Grid ----------------
struct GridOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
};

@vertex
fn vs_grid(@builtin(vertex_index) idx: u32) -> GridOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let p = quad[idx] * 60.0;
    let wp = vec3<f32>(p.x + floor(frame.cam_pos_time.x * 0.5) * 2.0, frame.fog_color_floor.w + 0.006, p.y + floor(frame.cam_pos_time.z * 0.5) * 2.0);
    var out: GridOut;
    out.world_pos = wp;
    out.clip_pos = frame.view_proj * vec4<f32>(wp, 1.0);
    return out;
}

@fragment
fn fs_grid(in: GridOut) -> @location(0) vec4<f32> {
    let coord = in.world_pos.xz * 0.5;
    let deriv = max(fwidth(coord), vec2<f32>(0.001));
    let grid = abs(fract(coord - 0.5) - 0.5) / deriv;
    let line = 1.0 - min(min(grid.x, grid.y), 1.0);

    let dist = length(in.world_pos.xz - frame.cam_pos_time.xz);
    let fade = clamp(1.0 - dist / 46.0, 0.0, 1.0);

    var col = vec3<f32>(0.36, 0.48, 0.64);
    var alpha = line * 0.24 * fade * fade;
    if abs(in.world_pos.z) < deriv.y * 1.4 {
        col = vec3<f32>(0.90, 0.34, 0.36);
        alpha = max(alpha, 0.55 * fade);
    }
    if abs(in.world_pos.x) < deriv.x * 1.4 {
        col = vec3<f32>(0.24, 0.72, 0.96);
        alpha = max(alpha, 0.55 * fade);
    }
    if alpha < 0.01 {
        discard;
    }
    return vec4<f32>(col, alpha);
}

// ---------------- 5. Fullscreen Blit into egui ----------------
@group(0) @binding(0) var blit_tex: texture_2d<f32>;
@group(0) @binding(1) var blit_samp: sampler;

struct BlitOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) idx: u32) -> BlitOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: BlitOut;
    out.pos = vec4<f32>(pts[idx], 0.0, 1.0);
    out.uv = uvs[idx];
    return out;
}

@fragment
fn fs_blit(in: BlitOut) -> @location(0) vec4<f32> {
    return textureSample(blit_tex, blit_samp, in.uv);
}
