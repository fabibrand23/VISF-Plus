//! The bone mapping Skyrim -> GTA and its calibration.
//!
//! Every GTA bone frame is a Skyrim bone frame turned by a constant rotation `C`:
//! `W_gta(b) = Z * W_sky(b') * C_b` (`Z` = half a turn about the vertical axis, the two games
//! look along opposite directions). A local GTA rotation therefore is
//! `L_gta(b) = C_parent^-1 * L_sky(b') * C_b`. Where GTA has several bones for one Skyrim bone
//! (spine, neck) each gets a share `w` of the Skyrim rotation: `C_parent^-1 * L_sky^w * C_b`.
//! GTA bones without a Skyrim counterpart keep a constant local rotation.
//!
//! The constants are not known from the skeletons; `calibrate` measures them on stages that
//! exist both as Skyrim file and as finished `.panim`, and reports how constant they are.

use crate::hkx::Clip;
use crate::math::{Quat, Vec3};
use crate::panim;
use crate::skel::{self, COM};
use std::collections::HashMap;

/// Half a turn about the vertical axis.
const Z: Quat = Quat::new(0.0, 0.0, 1.0, 0.0);

pub struct Bone {
    pub gta: &'static str,
    /// GTA bone whose frame this one hangs on ("" for the root).
    pub parent: &'static str,
    /// Skyrim bone whose local rotation drives this bone ("" = constant local rotation).
    pub sky: &'static str,
    /// Share of the Skyrim rotation (1 = all of it); negative = share of the last spine group.
    pub share: f32,
}

const fn b(gta: &'static str, parent: &'static str, sky: &'static str, share: f32) -> Bone {
    Bone { gta, parent, sky, share }
}

/// Share of Skyrim's upper spine bone taken by each of GTA's Spine3 and Spine4 (Spine5 takes
/// the rest). Measured by `calibrate`.
pub const UPPER_SPINE_SHARE: f32 = 0.35;

pub const BONES: &[Bone] = &[
    b("SKEL_ROOT", "", COM, 1.0),
    b("SKEL_Pelvis", "SKEL_ROOT", "NPC Pelvis [Pelv]", 1.0),
    b("SKEL_L_Thigh", "SKEL_Pelvis", "NPC L Thigh [LThg]", 1.0),
    b("SKEL_L_Calf", "SKEL_L_Thigh", "NPC L Calf [LClf]", 1.0),
    b("SKEL_L_Foot", "SKEL_L_Calf", "NPC L Foot [Lft ]", 1.0),
    b("SKEL_L_Toe0", "SKEL_L_Foot", "NPC L Toe0 [LToe]", 1.0),
    b("SKEL_L_Toe10", "SKEL_L_Toe0", "", 1.0),
    b("SKEL_L_Toe20", "SKEL_L_Toe0", "", 1.0),
    b("SKEL_R_Thigh", "SKEL_Pelvis", "NPC R Thigh [RThg]", 1.0),
    b("SKEL_R_Calf", "SKEL_R_Thigh", "NPC R Calf [RClf]", 1.0),
    b("SKEL_R_Foot", "SKEL_R_Calf", "NPC R Foot [Rft ]", 1.0),
    b("SKEL_R_Toe0", "SKEL_R_Foot", "NPC R Toe0 [RToe]", 1.0),
    b("SKEL_R_Toe10", "SKEL_R_Toe0", "", 1.0),
    b("SKEL_R_Toe20", "SKEL_R_Toe0", "", 1.0),
    b("SKEL_Spine_Root", "SKEL_ROOT", "NPC Spine [Spn0]", 0.5),
    b("SKEL_Spine0", "SKEL_Spine_Root", "NPC Spine [Spn0]", 0.5),
    b("SKEL_Spine1", "SKEL_Spine0", "NPC Spine1 [Spn1]", 0.5),
    b("SKEL_Spine2", "SKEL_Spine1", "NPC Spine1 [Spn1]", 0.5),
    b("SKEL_Spine3", "SKEL_Spine2", "NPC Spine2 [Spn2]", UPPER_SPINE_SHARE),
    b("SKEL_Spine4", "SKEL_Spine3", "NPC Spine2 [Spn2]", UPPER_SPINE_SHARE),
    b("SKEL_Spine5", "SKEL_Spine4", "NPC Spine2 [Spn2]", 1.0 - 2.0 * UPPER_SPINE_SHARE),
    b("SKEL_Spine6", "SKEL_Spine5", "", 1.0),
    b("SKEL_Neck0", "SKEL_Spine6", "NPC Neck [Neck]", 0.5),
    b("SKEL_Neck1", "SKEL_Neck0", "NPC Neck [Neck]", 0.5),
    b("SKEL_Neck2", "SKEL_Neck1", "", 1.0),
    b("SKEL_Head", "SKEL_Neck2", "NPC Head [Head]", 1.0),
    b("SKEL_L_Clavicle", "SKEL_Spine6", "NPC L Clavicle [LClv]", 1.0),
    b("SKEL_L_UpperArm", "SKEL_L_Clavicle", "NPC L UpperArm [LUar]", 1.0),
    b("SKEL_L_ForeArm", "SKEL_L_UpperArm", "NPC L Forearm [LLar]", 1.0),
    b("SKEL_L_Hand", "SKEL_L_ForeArm", "NPC L Hand [LHnd]", 1.0),
    b("SKEL_L_Finger00", "SKEL_L_Hand", "NPC L Finger00 [LF00]", 1.0),
    b("SKEL_L_Finger01", "SKEL_L_Finger00", "NPC L Finger01 [LF01]", 1.0),
    b("SKEL_L_Finger02", "SKEL_L_Finger01", "NPC L Finger02 [LF02]", 1.0),
    b("SKEL_L_Finger10", "SKEL_L_Hand", "", 1.0),
    b("SKEL_L_Finger11", "SKEL_L_Finger10", "NPC L Finger10 [LF10]", 1.0),
    b("SKEL_L_Finger12", "SKEL_L_Finger11", "NPC L Finger11 [LF11]", 1.0),
    b("SKEL_L_Finger13", "SKEL_L_Finger12", "NPC L Finger12 [LF12]", 1.0),
    b("SKEL_L_Finger20", "SKEL_L_Hand", "", 1.0),
    b("SKEL_L_Finger21", "SKEL_L_Finger20", "NPC L Finger20 [LF20]", 1.0),
    b("SKEL_L_Finger22", "SKEL_L_Finger21", "NPC L Finger21 [LF21]", 1.0),
    b("SKEL_L_Finger23", "SKEL_L_Finger22", "NPC L Finger22 [LF22]", 1.0),
    b("SKEL_L_Finger30", "SKEL_L_Hand", "", 1.0),
    b("SKEL_L_Finger31", "SKEL_L_Finger30", "NPC L Finger30 [LF30]", 1.0),
    b("SKEL_L_Finger32", "SKEL_L_Finger31", "NPC L Finger31 [LF31]", 1.0),
    b("SKEL_L_Finger33", "SKEL_L_Finger32", "NPC L Finger32 [LF32]", 1.0),
    b("SKEL_L_Finger40", "SKEL_L_Hand", "", 1.0),
    b("SKEL_L_Finger41", "SKEL_L_Finger40", "NPC L Finger40 [LF40]", 1.0),
    b("SKEL_L_Finger42", "SKEL_L_Finger41", "NPC L Finger41 [LF41]", 1.0),
    b("SKEL_L_Finger43", "SKEL_L_Finger42", "NPC L Finger42 [LF42]", 1.0),
    b("SKEL_R_Clavicle", "SKEL_Spine6", "NPC R Clavicle [RClv]", 1.0),
    b("SKEL_R_UpperArm", "SKEL_R_Clavicle", "NPC R UpperArm [RUar]", 1.0),
    b("SKEL_R_ForeArm", "SKEL_R_UpperArm", "NPC R Forearm [RLar]", 1.0),
    b("SKEL_R_Hand", "SKEL_R_ForeArm", "NPC R Hand [RHnd]", 1.0),
    b("SKEL_R_Finger00", "SKEL_R_Hand", "NPC R Finger00 [RF00]", 1.0),
    b("SKEL_R_Finger01", "SKEL_R_Finger00", "NPC R Finger01 [RF01]", 1.0),
    b("SKEL_R_Finger02", "SKEL_R_Finger01", "NPC R Finger02 [RF02]", 1.0),
    b("SKEL_R_Finger10", "SKEL_R_Hand", "", 1.0),
    b("SKEL_R_Finger11", "SKEL_R_Finger10", "NPC R Finger10 [RF10]", 1.0),
    b("SKEL_R_Finger12", "SKEL_R_Finger11", "NPC R Finger11 [RF11]", 1.0),
    b("SKEL_R_Finger13", "SKEL_R_Finger12", "NPC R Finger12 [RF12]", 1.0),
    b("SKEL_R_Finger20", "SKEL_R_Hand", "", 1.0),
    b("SKEL_R_Finger21", "SKEL_R_Finger20", "NPC R Finger20 [RF20]", 1.0),
    b("SKEL_R_Finger22", "SKEL_R_Finger21", "NPC R Finger21 [RF21]", 1.0),
    b("SKEL_R_Finger23", "SKEL_R_Finger22", "NPC R Finger22 [RF22]", 1.0),
    b("SKEL_R_Finger30", "SKEL_R_Hand", "", 1.0),
    b("SKEL_R_Finger31", "SKEL_R_Finger30", "NPC R Finger30 [RF30]", 1.0),
    b("SKEL_R_Finger32", "SKEL_R_Finger31", "NPC R Finger31 [RF31]", 1.0),
    b("SKEL_R_Finger33", "SKEL_R_Finger32", "NPC R Finger32 [RF32]", 1.0),
    b("SKEL_R_Finger40", "SKEL_R_Hand", "", 1.0),
    b("SKEL_R_Finger41", "SKEL_R_Finger40", "NPC R Finger40 [RF40]", 1.0),
    b("SKEL_R_Finger42", "SKEL_R_Finger41", "NPC R Finger41 [RF41]", 1.0),
    b("SKEL_R_Finger43", "SKEL_R_Finger42", "NPC R Finger42 [RF42]", 1.0),
];

/// `q` turned by only the share `w` of its angle.
pub fn pow(q: Quat, w: f32) -> Quat {
    let q = if q.w < 0.0 { q.neg() } else { q };
    let v = (q.x * q.x + q.y * q.y + q.z * q.z).sqrt();
    if v < 1e-9 {
        return Quat::IDENTITY;
    }
    let half = v.atan2(q.w) * w;
    let s = half.sin() / v;
    Quat::new(q.x * s, q.y * s, q.z * s, half.cos())
}

/// Mean of rotations that lie close together, and the largest distance to it (degrees).
pub fn mean(qs: &[Quat]) -> (Quat, f32) {
    let first = qs[0];
    let (mut x, mut y, mut z, mut w) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for q in qs {
        let s = if q.dot(first) < 0.0 { -1.0 } else { 1.0 };
        x += f64::from(q.x) * s;
        y += f64::from(q.y) * s;
        z += f64::from(q.z) * s;
        w += f64::from(q.w) * s;
    }
    let n = (x * x + y * y + z * z + w * w).sqrt();
    let m = Quat::new((x / n) as f32, (y / n) as f32, (z / n) as f32, (w / n) as f32);
    (m, qs.iter().map(|q| q.angle_to(m)).fold(0.0, f32::max))
}

/// The measured constants of one rig (0 = Jason, 1 = the woman).
#[derive(Clone, Default)]
pub struct Rig {
    /// `C_b` of every GTA bone.
    pub frame: HashMap<String, Quat>,
    /// Constant local rotation of the bones without a Skyrim counterpart, and the fallback for
    /// bones whose Skyrim track is missing in a file.
    pub local: HashMap<String, Quat>,
    /// Skyrim units -> metres.
    pub scale: f32,
    /// Height of the GTA root above the ground (subtracted from the scaled height).
    pub root_height: f32,
}

pub struct Sample<'a> {
    pub clip: &'a Clip,
    pub actor: &'a panim::Actor,
}

fn gta_rot<'a>(actor: &'a panim::Actor, bone: &str) -> Option<&'a Vec<Quat>> {
    let h = skel::joaat(bone);
    actor.tracks.iter().find(|t| t.bone_hash == h).and_then(|t| t.rot.as_ref())
}

fn sky_local(clip: &Clip, bone: &str) -> Option<Vec<Quat>> {
    if bone == COM {
        return skel::sky_world(clip, COM).map(|v| v.into_iter().map(|x| x.1).collect());
    }
    clip.track(bone).map(|t| t.iter().map(|x| x.1).collect())
}

/// Measures the constants of one rig. Returns them and one report line per bone.
pub fn calibrate(samples: &[Sample]) -> (Rig, Vec<String>) {
    let mut rig = Rig::default();
    let mut report = Vec::new();
    for bone in BONES {
        let mut cs = Vec::new();
        let mut locals = Vec::new();
        for s in samples {
            let Some(g) = gta_rot(s.actor, bone.gta) else { continue };
            locals.extend(g.iter().step_by(3).copied());
            if bone.sky.is_empty() {
                continue;
            }
            let Some(sk) = sky_local(s.clip, bone.sky) else { continue };
            for f in (0..g.len().min(sk.len())).step_by(3) {
                let c = if bone.parent.is_empty() {
                    Z.mul(sk[f]).conj().mul(g[f])
                } else {
                    pow(sk[f], bone.share).conj().mul(rig.frame[bone.parent]).mul(g[f])
                };
                cs.push(c.normalize());
            }
        }
        let (local, local_spread) = mean(&locals);
        rig.local.insert(bone.gta.to_string(), local);
        if bone.sky.is_empty() {
            rig.frame.insert(bone.gta.to_string(), rig.frame[bone.parent].mul(local).normalize());
            report.push(format!("{:18} constant                        spread {local_spread:6.3} deg", bone.gta));
        } else {
            let (c, spread) = mean(&cs);
            rig.frame.insert(bone.gta.to_string(), c);
            report.push(format!("{:18} <- {:28} spread {spread:6.3} deg  (moves {local_spread:6.2} deg, {} samples)", bone.gta, bone.sky, cs.len()));
        }
    }
    // Root translation: t = (-s x, -s y, s z - h).
    let (mut sxy_num, mut sxy_den) = (0.0f64, 0.0f64);
    let (mut n, mut sz, mut st, mut szz, mut szt) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut pts = Vec::new();
    for s in samples {
        let h = skel::joaat("SKEL_ROOT");
        let (Some(t), Some(w)) = (s.actor.tracks.iter().find(|t| t.bone_hash == h).and_then(|t| t.trans.as_ref()), skel::sky_world(s.clip, COM)) else { continue };
        for f in 0..t.len().min(w.len()) {
            let (p, g) = (w[f].0, t[f]);
            sxy_num += f64::from(-p.x * g.x - p.y * g.y);
            sxy_den += f64::from(p.x * p.x + p.y * p.y);
            n += 1.0;
            sz += f64::from(p.z);
            st += f64::from(g.z);
            szz += f64::from(p.z * p.z);
            szt += f64::from(p.z * g.z);
            pts.push((p, g));
        }
    }
    let s_xy = sxy_num / sxy_den;
    let s_z = (n * szt - sz * st) / (n * szz - sz * sz);
    let h = (s_z * sz - st) / n;
    rig.scale = s_xy as f32;
    rig.root_height = ((f64::from(rig.scale) * sz - st) / n) as f32;
    let worst = pts.iter().map(|(p, g)| root_translation(&rig, *p).sub(*g).len()).fold(0.0, f32::max);
    report.push(format!(
        "root translation: scale xy {s_xy:.6}, scale z {s_z:.6} (free fit, height {h:.4}); used scale {:.6}, height {:.4}; worst error {:.4} m",
        rig.scale, rig.root_height, worst
    ));
    (rig, report)
}

pub fn root_translation(rig: &Rig, com: Vec3) -> Vec3 {
    Vec3::new(-rig.scale * com.x, -rig.scale * com.y, rig.scale * com.z - rig.root_height)
}

/// Converts one Skyrim actor to a GTA actor of a `.panim`.
pub fn convert_actor(clip: &Clip, rig: &Rig, rig_kind: u16) -> panim::Actor {
    let frames = clip.frames;
    let mut rots: HashMap<&str, Vec<Quat>> = HashMap::new();
    for bone in BONES {
        let sky = if bone.sky.is_empty() { None } else { sky_local(clip, bone.sky) };
        let mut out: Vec<Quat> = match sky {
            None => vec![rig.local[bone.gta]; frames],
            Some(sk) => sk
                .iter()
                .map(|s| {
                    if bone.parent.is_empty() {
                        Z.mul(*s).mul(rig.frame[bone.gta])
                    } else {
                        rig.frame[bone.parent].conj().mul(pow(*s, bone.share)).mul(rig.frame[bone.gta])
                    }
                    .normalize()
                })
                .collect(),
        };
        // No sign flips from one frame to the next.
        for f in 1..out.len() {
            if out[f].dot(out[f - 1]) < 0.0 {
                out[f] = out[f].neg();
            }
        }
        rots.insert(bone.gta, out);
    }
    let com = skel::sky_world(clip, COM).unwrap_or_else(|| vec![(Vec3::ZERO, Quat::IDENTITY); frames]);
    let tracks = skel::GTA_BONES
        .iter()
        .map(|name| panim::Track {
            bone_hash: skel::joaat(name),
            rot: rots.remove(name),
            trans: match *name {
                "SKEL_ROOT" => Some(com.iter().map(|c| root_translation(rig, c.0)).collect()),
                "SKEL_Pelvis" | "SKEL_Spine_Root" => Some(vec![Vec3::ZERO; frames]),
                _ => None,
            },
        })
        .collect();
    panim::Actor { root_offset: Vec3::ZERO, root_yaw: 0.0, rig_kind, tracks }
}

/// Largest difference between two actors: (bone, degrees) and metres of root translation.
pub fn compare(a: &panim::Actor, b: &panim::Actor) -> ((String, f32), f32) {
    let mut worst = (String::new(), 0.0f32);
    let mut worst_t = 0.0f32;
    for (ta, tb) in a.tracks.iter().zip(&b.tracks) {
        if let (Some(ra), Some(rb)) = (&ta.rot, &tb.rot) {
            let d = ra.iter().zip(rb).map(|(x, y)| x.angle_to(*y)).fold(0.0, f32::max);
            if d > worst.1 {
                worst = (skel::gta_name(ta.bone_hash).to_string(), d);
            }
        }
        if let (Some(pa), Some(pb)) = (&ta.trans, &tb.trans) {
            worst_t = worst_t.max(pa.iter().zip(pb).map(|(x, y)| x.sub(*y).len()).fold(0.0, f32::max));
        }
    }
    (worst, worst_t)
}

// ---------------------------------------------------------------------------------------------
// Calibration file
// ---------------------------------------------------------------------------------------------

pub fn save(rigs: &[Rig; 2]) -> String {
    let mut out = String::from("# Measured by `skyrim-port calibrate`: constant rotations between Skyrim and GTA bone frames.\n");
    for (i, rig) in rigs.iter().enumerate() {
        out += &format!("rig {i} scale {:.7} height {:.5}\n", rig.scale, rig.root_height);
        for bone in BONES {
            let (f, l) = (rig.frame[bone.gta], rig.local[bone.gta]);
            out += &format!("bone {i} {} {:.7} {:.7} {:.7} {:.7} {:.7} {:.7} {:.7} {:.7}\n", bone.gta, f.x, f.y, f.z, f.w, l.x, l.y, l.z, l.w);
        }
    }
    out
}

pub fn load(text: &str) -> Result<[Rig; 2], String> {
    let mut rigs = [Rig::default(), Rig::default()];
    for line in text.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        let num = |s: &str| s.parse::<f32>().map_err(|_| format!("bad number in: {line}"));
        match p.as_slice() {
            ["rig", i, "scale", s, "height", h] => {
                let rig = rigs.get_mut(i.parse::<usize>().map_err(|_| "bad rig")?).ok_or("bad rig")?;
                rig.scale = num(s)?;
                rig.root_height = num(h)?;
            }
            ["bone", i, name, a, b, c, d, e, f, g, h] => {
                let rig = rigs.get_mut(i.parse::<usize>().map_err(|_| "bad rig")?).ok_or("bad rig")?;
                rig.frame.insert((*name).to_string(), Quat::new(num(a)?, num(b)?, num(c)?, num(d)?).normalize());
                rig.local.insert((*name).to_string(), Quat::new(num(e)?, num(f)?, num(g)?, num(h)?).normalize());
            }
            _ => {}
        }
    }
    for (i, rig) in rigs.iter().enumerate() {
        if rig.scale <= 0.0 || BONES.iter().any(|b| !rig.frame.contains_key(b.gta)) {
            return Err(format!("calibration of rig {i} is incomplete"));
        }
    }
    Ok(rigs)
}

/// Starting height correction of an actor (metres), from its mean root height above the ground.
/// GTA legs are longer than the scaled Skyrim ones, so the higher an actor stands the more it
/// sinks into the floor. Fitted on the 19 hand-tuned positions of the Billyy / Mandy packs
/// (they scatter about 5 cm around it).
pub fn height_offset(rig_kind: u16, mean_height: f32) -> f32 {
    let v = if rig_kind == 0 { 0.17 * mean_height - 0.03 } else { 0.13 * mean_height - 0.02 };
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_of_a_rotation() {
        let q = Quat::new(0.0, 0.0, (0.5f32).sin(), (0.5f32).cos()); // 1 rad about z
        let h = pow(q, 0.5);
        assert!((h.z - (0.25f32).sin()).abs() < 1e-6 && (h.w - (0.25f32).cos()).abs() < 1e-6);
        assert!(h.mul(h).angle_to(q) < 1e-3);
        // The same rotation written with the other sign gives the same share.
        assert!(pow(q.neg(), 0.5).angle_to(h) < 1e-3);
        assert_eq!(pow(Quat::IDENTITY, 0.35), Quat::IDENTITY);
        let (a, b_, c) = (pow(q, UPPER_SPINE_SHARE), pow(q, UPPER_SPINE_SHARE), pow(q, 1.0 - 2.0 * UPPER_SPINE_SHARE));
        assert!(a.mul(b_).mul(c).angle_to(q) < 1e-3, "the three upper spine shares add up to the whole");
    }

    #[test]
    fn mean_ignores_the_sign_of_a_quaternion() {
        let q = Quat::new(0.1, 0.2, 0.3, 0.9).normalize();
        let (m, spread) = mean(&[q, q.neg(), q]);
        assert!(m.angle_to(q) < 1e-3 && spread < 1e-3);
    }

    #[test]
    fn every_gta_bone_is_mapped_once_and_parents_come_first() {
        assert_eq!(BONES.len(), skel::GTA_BONES.len());
        for (i, bone) in BONES.iter().enumerate() {
            assert!(skel::GTA_BONES.contains(&bone.gta), "{}", bone.gta);
            assert_eq!(BONES.iter().filter(|x| x.gta == bone.gta).count(), 1, "{}", bone.gta);
            if !bone.parent.is_empty() {
                assert!(BONES[..i].iter().any(|x| x.gta == bone.parent), "{} before its parent", bone.gta);
            }
            if !bone.sky.is_empty() {
                assert!(skel::SKY_BONES.iter().any(|(s, _)| *s == bone.sky), "{}", bone.sky);
            }
        }
        assert_eq!(skel::joaat("SKEL_ROOT"), 0x6686_685C);
        assert_eq!(skel::joaat("SKEL_Pelvis"), 0x8133_DE19);
    }

    #[test]
    fn calibration_file_round_trip() {
        let mut rig = Rig { scale: 0.0131, root_height: 0.965, ..Rig::default() };
        for (i, bone) in BONES.iter().enumerate() {
            let q = Quat::new(0.1 * i as f32, 0.3, -0.2, 1.0).normalize();
            rig.frame.insert(bone.gta.to_string(), q);
            rig.local.insert(bone.gta.to_string(), q.conj());
        }
        let rigs = [rig.clone(), rig];
        let back = load(&save(&rigs)).unwrap();
        assert!((back[1].scale - 0.0131).abs() < 1e-6 && (back[0].root_height - 0.965).abs() < 1e-5);
        for bone in BONES {
            assert!(back[0].frame[bone.gta].angle_to(rigs[0].frame[bone.gta]) < 0.01);
            assert!(back[1].local[bone.gta].angle_to(rigs[1].local[bone.gta]) < 0.01);
        }
        assert!(load("rig 0 scale 0.0131 height 0.965\n").is_err());
    }

    #[test]
    fn standing_actors_are_lifted_lying_ones_hardly() {
        assert!((height_offset(0, 0.88) - 0.12).abs() < 0.001);
        assert!((height_offset(1, 0.88) - 0.094).abs() < 0.001);
        assert!(height_offset(0, 0.12).abs() < 0.02 && height_offset(1, 0.14).abs() < 0.01);
    }
}
