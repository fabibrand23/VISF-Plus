//! VISF `.panim` files: reader and writer (format of `mods/intimacy/src/pack.rs`).

use crate::math::{Quat, Vec3};

#[derive(Clone)]
pub struct Track {
    pub bone_hash: u32,
    pub rot: Option<Vec<Quat>>,
    pub trans: Option<Vec<Vec3>>,
}

#[derive(Clone)]
pub struct Actor {
    pub root_offset: Vec3,
    pub root_yaw: f32,
    pub rig_kind: u16,
    pub tracks: Vec<Track>,
}

#[derive(Clone)]
pub struct Panim {
    pub fps: f32,
    pub frames: usize,
    pub looping: bool,
    pub duration: f32,
    pub actors: Vec<Actor>,
}

fn u16_at(d: &[u8], o: &mut usize) -> Result<u16, String> {
    let v = d.get(*o..*o + 2).ok_or("eof")?;
    *o += 2;
    Ok(u16::from_le_bytes([v[0], v[1]]))
}
fn u32_at(d: &[u8], o: &mut usize) -> Result<u32, String> {
    let v = d.get(*o..*o + 4).ok_or("eof")?;
    *o += 4;
    Ok(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}
fn f32_at(d: &[u8], o: &mut usize) -> Result<f32, String> {
    Ok(f32::from_bits(u32_at(d, o)?))
}

pub fn parse(d: &[u8]) -> Result<Panim, String> {
    if d.len() < 32 || &d[0..4] != b"PANM" {
        return Err("not a PANM file".into());
    }
    let mut o = 4;
    let version = u16_at(d, &mut o)?;
    if version != 1 {
        return Err(format!("panim version {version}"));
    }
    let flags = u16_at(d, &mut o)?;
    let fps = f32_at(d, &mut o)?;
    let frames = u32_at(d, &mut o)? as usize;
    let actor_count = u16_at(d, &mut o)? as usize;
    let _ = u16_at(d, &mut o)?;
    let _total = u32_at(d, &mut o)?;
    let duration = f32_at(d, &mut o)?;
    let _ = u32_at(d, &mut o)?;
    let mut actors = Vec::new();
    for _ in 0..actor_count {
        let root_offset = Vec3::new(f32_at(d, &mut o)?, f32_at(d, &mut o)?, f32_at(d, &mut o)?);
        let root_yaw = f32_at(d, &mut o)?;
        let track_count = u16_at(d, &mut o)? as usize;
        let rig_kind = u16_at(d, &mut o)?;
        o += 12;
        let mut tracks = Vec::new();
        for _ in 0..track_count {
            let bone_hash = u32_at(d, &mut o)?;
            let channels = *d.get(o).ok_or("eof")?;
            o += 4;
            let rot = if channels & 1 != 0 {
                let mut v = Vec::with_capacity(frames);
                for _ in 0..frames {
                    v.push(Quat::new(f32_at(d, &mut o)?, f32_at(d, &mut o)?, f32_at(d, &mut o)?, f32_at(d, &mut o)?).normalize());
                }
                Some(v)
            } else {
                None
            };
            let trans = if channels & 2 != 0 {
                let mut v = Vec::with_capacity(frames);
                for _ in 0..frames {
                    v.push(Vec3::new(f32_at(d, &mut o)?, f32_at(d, &mut o)?, f32_at(d, &mut o)?));
                }
                Some(v)
            } else {
                None
            };
            tracks.push(Track { bone_hash, rot, trans });
        }
        actors.push(Actor { root_offset, root_yaw, rig_kind, tracks });
    }
    Ok(Panim { fps, frames, looping: flags & 1 != 0, duration, actors })
}

pub fn write(p: &Panim) -> Vec<u8> {
    let mut out = Vec::new();
    let total: usize = p.actors.iter().map(|a| a.tracks.len()).sum();
    out.extend_from_slice(b"PANM");
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(u16::from(p.looping)).to_le_bytes());
    out.extend_from_slice(&p.fps.to_le_bytes());
    out.extend_from_slice(&(p.frames as u32).to_le_bytes());
    out.extend_from_slice(&(p.actors.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&p.duration.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for a in &p.actors {
        for v in [a.root_offset.x, a.root_offset.y, a.root_offset.z, a.root_yaw] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(a.tracks.len() as u16).to_le_bytes());
        out.extend_from_slice(&a.rig_kind.to_le_bytes());
        out.extend_from_slice(&[0u8; 12]);
        for t in &a.tracks {
            out.extend_from_slice(&t.bone_hash.to_le_bytes());
            let ch = u8::from(t.rot.is_some()) | (u8::from(t.trans.is_some()) << 1);
            out.extend_from_slice(&[ch, 0, 0, 0]);
            if let Some(r) = &t.rot {
                for q in r {
                    for v in [q.x, q.y, q.z, q.w] {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
            if let Some(tr) = &t.trans {
                for v in tr {
                    for c in [v.x, v.y, v.z] {
                        out.extend_from_slice(&c.to_le_bytes());
                    }
                }
            }
        }
    }
    out
}
