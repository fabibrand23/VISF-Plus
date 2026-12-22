//! Reader for Skyrim animation files: Havok packfile (hk_2010.2.0-r1, 32- or 64-bit, little
//! endian) holding one `hkaSplineCompressedAnimation`. Decodes every transform track to
//! per-frame local translation / rotation; the track names come from the annotation tracks
//! (Skyrim writes the bone name of every track there).

use crate::math::{Quat, Vec3};
use std::collections::HashMap;

pub struct Clip {
    pub duration: f32,
    pub frames: usize,
    pub frame_duration: f32,
    /// Bone name of every transform track.
    pub names: Vec<String>,
    /// `tracks[track][frame]` = (local translation in Skyrim units, local rotation).
    pub tracks: Vec<Vec<(Vec3, Quat)>>,
}

impl Clip {
    pub fn track(&self, name: &str) -> Option<&Vec<(Vec3, Quat)>> {
        self.names.iter().position(|n| n == name).map(|i| &self.tracks[i])
    }
}

struct R<'a> {
    d: &'a [u8],
}

impl<'a> R<'a> {
    fn u8(&self, o: usize) -> Result<u8, String> {
        self.d.get(o).copied().ok_or_else(|| format!("read past end at {o:#x}"))
    }
    fn u32(&self, o: usize) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.d.get(o..o + 4).ok_or_else(|| format!("read past end at {o:#x}"))?.try_into().unwrap()))
    }
    fn f32(&self, o: usize) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32(o)?))
    }
    fn cstr(&self, o: usize) -> Result<String, String> {
        let s = self.d.get(o..).ok_or_else(|| format!("string past end at {o:#x}"))?;
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len().min(256));
        Ok(String::from_utf8_lossy(&s[..end]).into_owned())
    }
}

struct Section {
    start: usize,
    local: usize,
    global: usize,
    virt: usize,
    exports: usize,
}

pub fn parse(data: &[u8]) -> Result<Clip, String> {
    let r = R { d: data };
    if data.len() < 0x100 || r.u32(0)? != 0x57E0_E057 || r.u32(4)? != 0x10C0_C010 {
        return Err("not a Havok packfile".into());
    }
    let version = r.u32(0x0C)?;
    let ptr = r.u8(0x10)? as usize;
    if r.u8(0x11)? != 1 {
        return Err("big-endian packfile".into());
    }
    if ptr != 4 && ptr != 8 {
        return Err(format!("pointer size {ptr}"));
    }
    let num_sections = r.u32(0x14)? as usize;
    // Section headers follow the 0x40-byte header (version 11 has 16 more bytes per header).
    let hdr = if version >= 11 { 0x40 } else { 0x30 };
    let mut sections = Vec::new();
    let mut names = Vec::new();
    for i in 0..num_sections {
        let o = 0x40 + i * hdr;
        names.push(r.cstr(o)?);
        sections.push(Section {
            start: r.u32(o + 0x14)? as usize,
            local: r.u32(o + 0x18)? as usize,
            global: r.u32(o + 0x1C)? as usize,
            virt: r.u32(o + 0x20)? as usize,
            exports: r.u32(o + 0x24)? as usize,
        });
    }
    let ci = names.iter().position(|n| n == "__classnames__").ok_or("no __classnames__ section")?;
    let di = names.iter().position(|n| n == "__data__").ok_or("no __data__ section")?;
    let (cs, ds) = (&sections[ci], &sections[di]);

    // Local fixups: a pointer stored at `src` points to `dst` (both relative to the data section).
    let mut fix: HashMap<usize, usize> = HashMap::new();
    let mut o = ds.start + ds.local;
    while o + 8 <= ds.start + ds.global {
        let (s, d) = (r.u32(o)?, r.u32(o + 4)?);
        if s != 0xFFFF_FFFF {
            fix.insert(s as usize, d as usize);
        }
        o += 8;
    }
    // Virtual fixups: the object at `off` has the class named at `name_off` in __classnames__.
    let mut anim_off = None;
    let mut o = ds.start + ds.virt;
    while o + 12 <= ds.start + ds.exports {
        let (off, _sec, name_off) = (r.u32(o)?, r.u32(o + 4)?, r.u32(o + 8)?);
        if off != 0xFFFF_FFFF {
            let class = r.cstr(cs.start + name_off as usize)?;
            if class == "hkaSplineCompressedAnimation" {
                anim_off = Some(off as usize);
            } else if class.starts_with("hka") && class.ends_with("Animation") && class != "hkaAnimationContainer" && anim_off.is_none() {
                return Err(format!("unsupported animation class {class}"));
            }
        }
        o += 12;
    }
    let a = anim_off.ok_or("no hkaSplineCompressedAnimation in the file")?;
    let at = |rel: usize| ds.start + a + rel;

    // hkReferencedObject: vtable pointer + two u16 (+ padding to the pointer size).
    let base = if ptr == 8 { 16 } else { 8 };
    let duration = r.f32(at(base + 4))?;
    let n_tracks = r.u32(at(base + 8))? as usize;
    let n_floats = r.u32(at(base + 12))? as usize;
    let extracted = base + 16;
    let annotations = extracted + ptr;
    let arr = ptr + 8; // hkArray: pointer, size, capacity+flags
    let spline = annotations + arr;
    let num_frames = r.u32(at(spline))? as usize;
    let num_blocks = r.u32(at(spline + 4))? as usize;
    let max_frames_per_block = r.u32(at(spline + 8))? as usize;
    let mask_size = r.u32(at(spline + 12))? as usize;
    let frame_duration = r.f32(at(spline + 24))?;
    // (blockDuration, blockInverseDuration, frameDuration) then the arrays, aligned to the pointer size.
    let mut p = spline + 28;
    p = p.div_ceil(ptr) * ptr;
    let block_offsets = p;
    let data_arr = p + 4 * arr;

    if n_tracks == 0 || n_tracks > 1024 || num_frames == 0 || num_frames > 100_000 || num_blocks == 0 || max_frames_per_block < 2 {
        return Err(format!("implausible animation header: tracks={n_tracks} frames={num_frames} blocks={num_blocks} maxFramesPerBlock={max_frames_per_block}"));
    }

    let array = |rel: usize| -> Result<(usize, usize), String> {
        let size = r.u32(at(rel + ptr))? as usize;
        if size == 0 {
            return Ok((0, 0));
        }
        let dst = fix.get(&(a + rel)).ok_or_else(|| format!("array at +{rel:#x} has no fixup"))?;
        Ok((ds.start + dst, size))
    };

    // Track names from the annotation tracks.
    let (ann_ptr, ann_n) = array(annotations)?;
    let ann_size = ptr + arr;
    let mut track_names = Vec::with_capacity(n_tracks);
    for i in 0..n_tracks {
        let name = if i < ann_n {
            let field = ann_ptr + i * ann_size - ds.start;
            match fix.get(&field) {
                Some(dst) => r.cstr(ds.start + dst)?,
                None => String::new(),
            }
        } else {
            String::new()
        };
        track_names.push(name);
    }

    let (bo_ptr, bo_n) = array(block_offsets)?;
    let (data_ptr, data_n) = array(data_arr)?;
    if bo_n < num_blocks || data_n == 0 {
        return Err("spline data missing".into());
    }
    let blob = data.get(data_ptr..data_ptr + data_n).ok_or("spline data past end")?;

    let mut tracks = vec![Vec::with_capacity(num_frames); n_tracks];
    let per_block = max_frames_per_block - 1;
    for b in 0..num_blocks {
        let start = r.u32(bo_ptr + 4 * b)? as usize;
        let block = Block::parse(blob, start, n_tracks, n_floats, mask_size)?;
        let first = b * per_block;
        let last = if b + 1 == num_blocks { num_frames - 1 } else { first + per_block - 1 };
        for frame in first..=last.min(num_frames - 1) {
            let local = (frame - first) as f32;
            for (t, tr) in block.tracks.iter().enumerate() {
                tracks[t].push((tr.pos.eval(local), tr.rot.eval(local)));
            }
        }
    }
    if tracks.iter().any(|t| t.len() != num_frames) {
        return Err(format!("decoded {} frames, header says {num_frames}", tracks[0].len()));
    }
    Ok(Clip { duration, frames: num_frames, frame_duration, names: track_names, tracks })
}

// ---------------------------------------------------------------------------------------------
// Spline block
// ---------------------------------------------------------------------------------------------

struct Spline {
    degree: usize,
    knots: Vec<f32>,
}

impl Spline {
    /// Basis functions of the span that holds `u` (The NURBS Book, A2.1 / A2.2).
    fn basis(&self, n: usize, u: f32) -> (usize, [f32; 4]) {
        let p = self.degree;
        let k = &self.knots;
        let span = if u >= k[n + 1] {
            n
        } else {
            let (mut low, mut high) = (p, n + 1);
            let mut mid = (low + high) / 2;
            while u < k[mid] || u >= k[mid + 1] {
                if u < k[mid] {
                    high = mid;
                } else {
                    low = mid;
                }
                mid = (low + high) / 2;
            }
            mid
        };
        let mut nb = [0.0f32; 4];
        let (mut left, mut right) = ([0.0f32; 4], [0.0f32; 4]);
        nb[0] = 1.0;
        for j in 1..=p {
            left[j] = u - k[span + 1 - j];
            right[j] = k[span + j] - u;
            let mut saved = 0.0;
            for r in 0..j {
                let den = right[r + 1] + left[j - r];
                let temp = if den != 0.0 { nb[r] / den } else { 0.0 };
                nb[r] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            nb[j] = saved;
        }
        (span, nb)
    }
}

enum VecTrack {
    Static(Vec3),
    /// Spline, control points (one per knot span end), per component either animated or constant.
    Spline(Spline, Vec<Vec3>),
}

impl VecTrack {
    fn eval(&self, u: f32) -> Vec3 {
        match self {
            VecTrack::Static(v) => *v,
            VecTrack::Spline(s, cp) => {
                let n = cp.len() - 1;
                let (span, nb) = s.basis(n, u);
                let mut out = Vec3::ZERO;
                for i in 0..=s.degree {
                    out = out.add(cp[span - s.degree + i].scale(nb[i]));
                }
                out
            }
        }
    }
}

enum RotTrack {
    Static(Quat),
    Spline(Spline, Vec<Quat>),
}

impl RotTrack {
    fn eval(&self, u: f32) -> Quat {
        match self {
            RotTrack::Static(q) => *q,
            RotTrack::Spline(s, cp) => {
                let n = cp.len() - 1;
                let (span, nb) = s.basis(n, u);
                let (mut x, mut y, mut z, mut w) = (0.0, 0.0, 0.0, 0.0);
                for i in 0..=s.degree {
                    let q = cp[span - s.degree + i];
                    x += q.x * nb[i];
                    y += q.y * nb[i];
                    z += q.z * nb[i];
                    w += q.w * nb[i];
                }
                Quat::new(x, y, z, w).normalize()
            }
        }
    }
}

struct Track {
    pos: VecTrack,
    rot: RotTrack,
}

struct Block {
    tracks: Vec<Track>,
}

struct Cur<'a> {
    d: &'a [u8],
    o: usize,
    base: usize,
}

impl Cur<'_> {
    fn need(&self, n: usize) -> Result<(), String> {
        if self.o + n > self.d.len() { Err(format!("spline block read past end at {:#x}", self.o)) } else { Ok(()) }
    }
    fn u8(&mut self) -> Result<u8, String> {
        self.need(1)?;
        self.o += 1;
        Ok(self.d[self.o - 1])
    }
    fn u16(&mut self) -> Result<u16, String> {
        self.need(2)?;
        self.o += 2;
        Ok(u16::from_le_bytes([self.d[self.o - 2], self.d[self.o - 1]]))
    }
    fn f32(&mut self) -> Result<f32, String> {
        self.need(4)?;
        self.o += 4;
        Ok(f32::from_le_bytes(self.d[self.o - 4..self.o].try_into().unwrap()))
    }
    fn align(&mut self, a: usize) {
        let rel = self.o - self.base;
        self.o = self.base + rel.div_ceil(a) * a;
    }
    fn spline_header(&mut self) -> Result<(Spline, usize), String> {
        let n = self.u16()? as usize;
        let degree = self.u8()? as usize;
        if degree == 0 || degree > 3 {
            return Err(format!("spline degree {degree}"));
        }
        let mut knots = Vec::with_capacity(n + degree + 2);
        for _ in 0..n + degree + 2 {
            knots.push(self.u8()? as f32);
        }
        Ok((Spline { degree, knots }, n))
    }
}

impl Block {
    fn parse(blob: &[u8], start: usize, n_tracks: usize, n_floats: usize, mask_size: usize) -> Result<Self, String> {
        if start + n_tracks * 4 + n_floats > blob.len() {
            return Err("block offset past the spline data".into());
        }
        let masks = &blob[start..start + n_tracks * 4];
        let mut c = Cur { d: blob, o: start + mask_size.max((n_tracks * 4 + n_floats).div_ceil(4) * 4), base: start };
        let mut tracks = Vec::with_capacity(n_tracks);
        for t in 0..n_tracks {
            let (quant, pos_t, rot_t, scale_t) = (masks[t * 4], masks[t * 4 + 1], masks[t * 4 + 2], masks[t * 4 + 3]);
            let pos = read_vec(&mut c, pos_t, quant & 3, 0.0)?;
            c.align(4);
            let rot = read_rot(&mut c, rot_t, (quant >> 2) & 0xF)?;
            c.align(4);
            let _scale = read_vec(&mut c, scale_t, (quant >> 6) & 3, 1.0)?;
            c.align(4);
            tracks.push(Track { pos, rot });
        }
        Ok(Block { tracks })
    }
}

fn read_vec(c: &mut Cur, types: u8, quant: u8, identity: f32) -> Result<VecTrack, String> {
    let is_static = |i: usize| types & (1 << i) != 0;
    let is_spline = |i: usize| types & (0x10 << i) != 0;
    if types & 0xF0 == 0 {
        let mut v = [identity; 3];
        for (i, slot) in v.iter_mut().enumerate() {
            if is_static(i) {
                *slot = c.f32()?;
            }
        }
        return Ok(VecTrack::Static(Vec3::new(v[0], v[1], v[2])));
    }
    let (spline, n) = c.spline_header()?;
    c.align(4);
    let mut fixed = [identity; 3];
    let mut range = [(0.0f32, 0.0f32); 3];
    for i in 0..3 {
        if is_spline(i) {
            range[i] = (c.f32()?, c.f32()?);
        } else if is_static(i) {
            fixed[i] = c.f32()?;
        }
    }
    let mut cps = Vec::with_capacity(n + 1);
    for _ in 0..=n {
        let mut v = fixed;
        for i in 0..3 {
            if is_spline(i) {
                let f = match quant {
                    0 => c.u8()? as f32 / 255.0,
                    1 => c.u16()? as f32 / 65535.0,
                    q => return Err(format!("vector quantization {q}")),
                };
                v[i] = range[i].0 + (range[i].1 - range[i].0) * f;
            }
        }
        cps.push(Vec3::new(v[0], v[1], v[2]));
    }
    Ok(VecTrack::Spline(spline, cps))
}

fn read_rot(c: &mut Cur, types: u8, quant: u8) -> Result<RotTrack, String> {
    let align = match quant {
        0 => 4, // POLAR32
        1 => 1, // THREECOMP40
        2 => 2, // THREECOMP48
        3 => 1, // THREECOMP24
        4 => 2, // STRAIGHT16
        5 => 4, // UNCOMPRESSED
        q => return Err(format!("rotation quantization {q}")),
    };
    if types & 0xF0 != 0 {
        let (spline, n) = c.spline_header()?;
        c.align(align);
        let mut cps = Vec::with_capacity(n + 1);
        for _ in 0..=n {
            cps.push(read_quat(c, quant)?);
        }
        // Neighbouring control points on the same half of the sphere, so blending never flips.
        for i in 1..cps.len() {
            let (a, b): (Quat, Quat) = (cps[i - 1], cps[i]);
            if a.dot(b) < 0.0 {
                cps[i] = Quat::new(-b.x, -b.y, -b.z, -b.w);
            }
        }
        Ok(RotTrack::Spline(spline, cps))
    } else if types & 0x0F != 0 {
        c.align(align);
        Ok(RotTrack::Static(read_quat(c, quant)?))
    } else {
        Ok(RotTrack::Static(Quat::IDENTITY))
    }
}

fn read_quat(c: &mut Cur, quant: u8) -> Result<Quat, String> {
    match quant {
        1 => {
            // THREECOMP40: three 12-bit components, 2 bits for the index of the dropped (largest)
            // component, 1 bit for its sign.
            c.need(5)?;
            let mut v = 0u64;
            for i in 0..5 {
                v |= (c.d[c.o + i] as u64) << (8 * i);
            }
            c.o += 5;
            const FRACTAL: f32 = 0.000_345_436;
            let comp = |shift: u32| (((v >> shift) & 0xFFF) as i32 - 2047) as f32 * FRACTAL;
            let (a, b, d) = (comp(0), comp(12), comp(24));
            let idx = ((v >> 36) & 3) as usize;
            let neg = (v >> 38) & 1 != 0;
            let mut w = (1.0 - a * a - b * b - d * d).max(0.0).sqrt();
            if neg {
                w = -w;
            }
            let q = match idx {
                0 => [w, a, b, d],
                1 => [a, w, b, d],
                2 => [a, b, w, d],
                _ => [a, b, d, w],
            };
            Ok(Quat::new(q[0], q[1], q[2], q[3]).normalize())
        }
        5 => Ok(Quat::new(c.f32()?, c.f32()?, c.f32()?, c.f32()?).normalize()),
        q => Err(format!("rotation quantization type {q} is not supported")),
    }
}
