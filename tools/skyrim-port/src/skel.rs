//! The two skeletons: Skyrim (XPMSE) bone hierarchy and the GTA bone names of a `.panim`.

use crate::hkx::Clip;
use crate::math::{Quat, Vec3};

pub const ROOT: &str = "NPC Root [Root]";
pub const COM: &str = "NPC COM [COM ]";

/// (bone, parent) of every Skyrim bone the converter looks at.
pub const SKY_BONES: &[(&str, &str)] = &[
    (ROOT, ""),
    (COM, ROOT),
    ("NPC Pelvis [Pelv]", COM),
    ("NPC L Thigh [LThg]", "NPC Pelvis [Pelv]"),
    ("NPC L Calf [LClf]", "NPC L Thigh [LThg]"),
    ("NPC L Foot [Lft ]", "NPC L Calf [LClf]"),
    ("NPC L Toe0 [LToe]", "NPC L Foot [Lft ]"),
    ("NPC R Thigh [RThg]", "NPC Pelvis [Pelv]"),
    ("NPC R Calf [RClf]", "NPC R Thigh [RThg]"),
    ("NPC R Foot [Rft ]", "NPC R Calf [RClf]"),
    ("NPC R Toe0 [RToe]", "NPC R Foot [Rft ]"),
    ("NPC Spine [Spn0]", COM),
    ("NPC Spine1 [Spn1]", "NPC Spine [Spn0]"),
    ("NPC Spine2 [Spn2]", "NPC Spine1 [Spn1]"),
    ("NPC Neck [Neck]", "NPC Spine2 [Spn2]"),
    ("NPC Head [Head]", "NPC Neck [Neck]"),
    ("NPC L Clavicle [LClv]", "NPC Spine2 [Spn2]"),
    ("NPC L UpperArm [LUar]", "NPC L Clavicle [LClv]"),
    ("NPC L Forearm [LLar]", "NPC L UpperArm [LUar]"),
    ("NPC L Hand [LHnd]", "NPC L Forearm [LLar]"),
    ("NPC R Clavicle [RClv]", "NPC Spine2 [Spn2]"),
    ("NPC R UpperArm [RUar]", "NPC R Clavicle [RClv]"),
    ("NPC R Forearm [RLar]", "NPC R UpperArm [RUar]"),
    ("NPC R Hand [RHnd]", "NPC R Forearm [RLar]"),
    ("NPC L Finger00 [LF00]", "NPC L Hand [LHnd]"),
    ("NPC L Finger01 [LF01]", "NPC L Finger00 [LF00]"),
    ("NPC L Finger02 [LF02]", "NPC L Finger01 [LF01]"),
    ("NPC L Finger10 [LF10]", "NPC L Hand [LHnd]"),
    ("NPC L Finger11 [LF11]", "NPC L Finger10 [LF10]"),
    ("NPC L Finger12 [LF12]", "NPC L Finger11 [LF11]"),
    ("NPC L Finger20 [LF20]", "NPC L Hand [LHnd]"),
    ("NPC L Finger21 [LF21]", "NPC L Finger20 [LF20]"),
    ("NPC L Finger22 [LF22]", "NPC L Finger21 [LF21]"),
    ("NPC L Finger30 [LF30]", "NPC L Hand [LHnd]"),
    ("NPC L Finger31 [LF31]", "NPC L Finger30 [LF30]"),
    ("NPC L Finger32 [LF32]", "NPC L Finger31 [LF31]"),
    ("NPC L Finger40 [LF40]", "NPC L Hand [LHnd]"),
    ("NPC L Finger41 [LF41]", "NPC L Finger40 [LF40]"),
    ("NPC L Finger42 [LF42]", "NPC L Finger41 [LF41]"),
    ("NPC R Finger00 [RF00]", "NPC R Hand [RHnd]"),
    ("NPC R Finger01 [RF01]", "NPC R Finger00 [RF00]"),
    ("NPC R Finger02 [RF02]", "NPC R Finger01 [RF01]"),
    ("NPC R Finger10 [RF10]", "NPC R Hand [RHnd]"),
    ("NPC R Finger11 [RF11]", "NPC R Finger10 [RF10]"),
    ("NPC R Finger12 [RF12]", "NPC R Finger11 [RF11]"),
    ("NPC R Finger20 [RF20]", "NPC R Hand [RHnd]"),
    ("NPC R Finger21 [RF21]", "NPC R Finger20 [RF20]"),
    ("NPC R Finger22 [RF22]", "NPC R Finger21 [RF21]"),
    ("NPC R Finger30 [RF30]", "NPC R Hand [RHnd]"),
    ("NPC R Finger31 [RF31]", "NPC R Finger30 [RF30]"),
    ("NPC R Finger32 [RF32]", "NPC R Finger31 [RF31]"),
    ("NPC R Finger40 [RF40]", "NPC R Hand [RHnd]"),
    ("NPC R Finger41 [RF41]", "NPC R Finger40 [RF40]"),
    ("NPC R Finger42 [RF42]", "NPC R Finger41 [RF41]"),
    ("NPC L ForearmTwist1 [LLt1]", "NPC L Forearm [LLar]"),
    ("NPC L ForearmTwist2 [LLt2]", "NPC L Forearm [LLar]"),
    ("NPC L UpperarmTwist1 [LUt1]", "NPC L UpperArm [LUar]"),
    ("NPC L UpperarmTwist2 [LUt2]", "NPC L UpperarmTwist1 [LUt1]"),
    ("NPC R ForearmTwist1 [RLt1]", "NPC R Forearm [RLar]"),
    ("NPC R ForearmTwist2 [RLt2]", "NPC R Forearm [RLar]"),
    ("NPC R UpperarmTwist1 [RUt1]", "NPC R UpperArm [RUar]"),
    ("NPC R UpperarmTwist2 [RUt2]", "NPC R UpperarmTwist1 [RUt1]"),
];

pub fn sky_parent(bone: &str) -> Option<&'static str> {
    SKY_BONES.iter().find(|(b, _)| *b == bone).map(|(_, p)| *p)
}

/// Bones from the root down to `bone` (inclusive).
pub fn sky_chain(bone: &str) -> Vec<&'static str> {
    let mut chain = Vec::new();
    let mut cur = SKY_BONES.iter().find(|(b, _)| *b == bone).map(|(b, _)| *b);
    while let Some(b) = cur {
        chain.push(b);
        cur = sky_parent(b).filter(|p| !p.is_empty());
    }
    chain.reverse();
    chain
}

/// Rotation of `desc` relative to `anc` ("" = the actor's space) for every frame.
pub fn sky_relative(clip: &Clip, anc: &str, desc: &str) -> Option<Vec<Quat>> {
    let chain = sky_chain(desc);
    let start = if anc.is_empty() { 0 } else { chain.iter().position(|b| *b == anc)? + 1 };
    let tracks: Option<Vec<_>> = chain[start..].iter().map(|b| clip.track(b)).collect();
    let tracks = tracks?;
    Some(
        (0..clip.frames)
            .map(|f| tracks.iter().fold(Quat::IDENTITY, |acc, t| acc.mul(t[f].1)).normalize())
            .collect(),
    )
}

/// Position and rotation of `bone` in the actor's space for every frame.
pub fn sky_world(clip: &Clip, bone: &str) -> Option<Vec<(Vec3, Quat)>> {
    let chain = sky_chain(bone);
    let tracks: Option<Vec<_>> = chain.iter().map(|b| clip.track(b)).collect();
    let tracks = tracks?;
    Some(
        (0..clip.frames)
            .map(|f| {
                let (mut p, mut q) = (Vec3::ZERO, Quat::IDENTITY);
                for t in &tracks {
                    p = p.add(q.rotate(t[f].0));
                    q = q.mul(t[f].1).normalize();
                }
                (p, q)
            })
            .collect(),
    )
}

pub fn joaat(s: &str) -> u32 {
    let mut h: u32 = 0;
    for b in s.bytes() {
        h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// The 72 GTA bones of a `.panim` actor, in file order.
pub const GTA_BONES: &[&str] = &[
    "SKEL_ROOT", "SKEL_Pelvis", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot", "SKEL_L_Toe0", "SKEL_R_Thigh", "SKEL_R_Calf",
    "SKEL_R_Foot", "SKEL_R_Toe0", "SKEL_Spine_Root", "SKEL_Spine0", "SKEL_Spine1", "SKEL_Spine2", "SKEL_Spine3", "SKEL_Spine4",
    "SKEL_Spine5", "SKEL_Spine6", "SKEL_L_Clavicle", "SKEL_L_UpperArm", "SKEL_L_ForeArm", "SKEL_L_Hand", "SKEL_L_Finger00",
    "SKEL_L_Finger01", "SKEL_L_Finger02", "SKEL_L_Finger10", "SKEL_L_Finger11", "SKEL_L_Finger12", "SKEL_L_Finger13",
    "SKEL_L_Finger20", "SKEL_L_Finger21", "SKEL_L_Finger22", "SKEL_L_Finger23", "SKEL_L_Finger30", "SKEL_L_Finger31",
    "SKEL_L_Finger32", "SKEL_L_Finger33", "SKEL_L_Finger40", "SKEL_L_Finger41", "SKEL_L_Finger42", "SKEL_L_Finger43",
    "SKEL_Neck0", "SKEL_Neck1", "SKEL_Neck2", "SKEL_Head", "SKEL_R_Clavicle", "SKEL_R_UpperArm", "SKEL_R_ForeArm", "SKEL_R_Hand",
    "SKEL_R_Finger00", "SKEL_R_Finger01", "SKEL_R_Finger02", "SKEL_R_Finger10", "SKEL_R_Finger11", "SKEL_R_Finger12",
    "SKEL_R_Finger13", "SKEL_R_Finger20", "SKEL_R_Finger21", "SKEL_R_Finger22", "SKEL_R_Finger23", "SKEL_R_Finger30",
    "SKEL_R_Finger31", "SKEL_R_Finger32", "SKEL_R_Finger33", "SKEL_R_Finger40", "SKEL_R_Finger41", "SKEL_R_Finger42",
    "SKEL_R_Finger43", "SKEL_L_Toe10", "SKEL_L_Toe20", "SKEL_R_Toe10", "SKEL_R_Toe20",
];

pub fn gta_name(hash: u32) -> &'static str {
    GTA_BONES.iter().find(|n| joaat(n) == hash).copied().unwrap_or("?")
}
