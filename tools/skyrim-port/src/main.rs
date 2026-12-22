//! Converts Skyrim SexLab (SLAL) pair animations into VISF `.panim` packs. See `convert.rs` for
//! the method and `skyrim_v1.txt` for the positions of the pack "Skyrim V1".

mod convert;
mod hkx;
mod math;
mod panim;
mod skel;

use math::Quat;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("inspect") => inspect(&args[1..]),
        Some("match") => match_stages(&args[1..]),
        Some("survey") => survey(&args[1..]),
        Some("dump") => dump(&args[1..]),
        Some("calibrate") => calibrate(&args[1..]),
        Some("heights") => heights(&args[1..]),
        Some("build") => build(&args[1..]),
        Some("solo") => solo(&args[1..]),
        Some("solo-survey") => solo_survey(&args[1..]),
        Some("present") => present(&args[1..]),
        Some("novel") => novel(&args[1..]),
        _ => {
            eprintln!(
                "skyrim-port: Skyrim SexLab pair animations (.hkx) -> VISF .panim packs\n\
                 \n\
                 build <spec.txt> <calibration.txt> <Skyrim packs root> <out dir>   convert the positions of a spec into a pack\n\
                 calibrate <hkx dir> <file.panim>... [--write <calibration.txt>]     measure the bone mapping on finished ports and check it\n\
                 solo <spec.txt> <calibration.txt> <Skyrim packs root> <out dir>    convert one-woman animations (the extra girl's solo loops)\n\
                 solo-survey <calibration.txt> <file.hkx>...                        posture of one-actor stages: hip height, lowest point, drift\n\
                 \n\
                 Diagnostics:\n\
                 inspect <file.hkx>...            frames, length, tracks (TRACKS=1: every track)\n\
                 match <hkx dir> <file.panim>...  which Skyrim stage a finished .panim was made from\n\
                 survey <hkx dir> <file.panim>... which Skyrim bone moves like each GTA bone\n\
                 dump <hkx dir> <file.panim>...   spine, neck and root values of both sides\n\
                 heights <file.panim>...          mean root height and place of every actor\n\
                 present <calibration.txt> <Skyrim packs root> <file.panim>...  which Skyrim stage each finished position is (or resembles)\n\
                 novel <calibration.txt> <spec with dir lines> <Skyrim packs root> <candidates.txt> <file.panim>...  candidates ranked by how different they look from the finished positions"
            );
            2
        }
    };
    std::process::exit(code);
}

fn inspect(files: &[String]) -> i32 {
    let mut bad = 0;
    for f in files {
        let name = Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(f).map_err(|e| e.to_string()).and_then(|d| hkx::parse(&d)) {
            Ok(c) => {
                println!("{name}: {} frames, {:.3} s, {:.2} fps, {} tracks", c.frames, c.duration, 1.0 / c.frame_duration, c.names.len());
                if std::env::var("TRACKS").is_ok() {
                    for (i, n) in c.names.iter().enumerate() {
                        let (p0, q0) = c.tracks[i][0];
                        println!("  {i:3} {n:28} pos0=({:7.2} {:7.2} {:7.2}) rot0=({:6.3} {:6.3} {:6.3} {:6.3})", p0.x, p0.y, p0.z, q0.x, q0.y, q0.z, q0.w);
                    }
                }
            }
            Err(e) => {
                bad += 1;
                println!("{name}: ERROR {e}");
            }
        }
    }
    i32::from(bad > 0)
}

/// How far a rotation track has turned from its first frame, per frame (degrees). The same for
/// two tracks that differ only by constant rotations on either side (q = A r B).
pub fn signature(q: &[Quat]) -> Vec<f32> {
    let q0 = q[0];
    q.iter().map(|x| x.angle_to(q0)).collect()
}

fn sig_dist(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
}

fn hkx_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hkx"))).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Finds, for every actor of every given `.panim`, the Skyrim stage file it was made from: the
/// one whose knee and elbow rotations move exactly like four of the actor's tracks.
fn match_stages(args: &[String]) -> i32 {
    let Some(dir) = args.first() else { return 2 };
    const HINGES: [&str; 4] = ["NPC L Calf [LClf]", "NPC R Calf [RClf]", "NPC L Forearm [LLar]", "NPC R Forearm [RLar]"];
    // Signatures of the four hinges of every stage file.
    let mut stages: Vec<(String, usize, Vec<Vec<f32>>, f32)> = Vec::new();
    for f in hkx_files(Path::new(dir)) {
        let Ok(data) = std::fs::read(&f) else { continue };
        let Ok(clip) = hkx::parse(&data) else { continue };
        let sigs: Vec<Vec<f32>> = HINGES
            .iter()
            .filter_map(|h| clip.track(h).map(|t| signature(&t.iter().map(|x| x.1).collect::<Vec<_>>())))
            .collect();
        if sigs.len() == 4 {
            let motion = sigs.iter().map(|s| s.iter().cloned().fold(0.0, f32::max)).sum::<f32>();
            stages.push((f.file_stem().unwrap().to_string_lossy().into_owned(), clip.frames, sigs, motion));
        }
    }
    println!("{} stage files with all four hinges", stages.len());
    for pf in &args[1..] {
        let Ok(p) = std::fs::read(pf).map_err(|e| e.to_string()).and_then(|d| panim::parse(&d)) else {
            println!("{pf}: cannot read");
            continue;
        };
        let name = Path::new(pf).file_stem().unwrap().to_string_lossy().into_owned();
        for (ai, actor) in p.actors.iter().enumerate() {
            let tsigs: Vec<Vec<f32>> = actor.tracks.iter().filter_map(|t| t.rot.as_ref().map(|r| signature(r))).collect();
            let mut best: Vec<(f32, &str, f32)> = Vec::new();
            for (sname, frames, sigs, motion) in &stages {
                if *frames != p.frames {
                    continue;
                }
                // Each hinge must be matched by some track of the actor.
                let d: f32 = sigs.iter().map(|s| tsigs.iter().map(|t| sig_dist(t, s)).fold(f32::MAX, f32::min)).sum::<f32>() / 4.0;
                best.push((d, sname, *motion));
            }
            best.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let top: Vec<String> = best.iter().take(3).map(|(d, n, m)| format!("{n} ({d:.3} deg, motion {m:.0})")).collect();
            println!("{name} actor{ai} (rig {}): {}", actor.rig_kind, top.join(" | "));
        }
    }
    0
}

/// Loads every stage file of `dir` once.
fn load_stages(dir: &Path) -> Vec<(String, hkx::Clip)> {
    hkx_files(dir)
        .into_iter()
        .filter_map(|f| {
            let clip = hkx::parse(&std::fs::read(&f).ok()?).ok()?;
            Some((f.file_stem()?.to_string_lossy().into_owned(), clip))
        })
        .collect()
}

const HINGES: [&str; 4] = ["NPC L Calf [LClf]", "NPC R Calf [RClf]", "NPC L Forearm [LLar]", "NPC R Forearm [RLar]"];

/// The stage an actor of a `.panim` was made from, if one fits (its four hinges within 0.01 deg).
fn source_stage<'a>(stages: &'a [(String, hkx::Clip)], frames: usize, actor: &panim::Actor) -> Option<&'a (String, hkx::Clip)> {
    let tsigs: Vec<Vec<f32>> = actor.tracks.iter().filter_map(|t| t.rot.as_ref().map(|r| signature(r))).collect();
    let mut best: Option<(f32, &(String, hkx::Clip))> = None;
    for st in stages {
        if st.1.frames != frames {
            continue;
        }
        let sigs: Vec<Vec<f32>> = HINGES
            .iter()
            .filter_map(|h| st.1.track(h).map(|t| signature(&t.iter().map(|x| x.1).collect::<Vec<_>>())))
            .collect();
        if sigs.len() != 4 {
            continue;
        }
        let d: f32 = sigs.iter().map(|s| tsigs.iter().map(|t| sig_dist(t, s)).fold(f32::MAX, f32::min)).sum::<f32>() / 4.0;
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, st));
        }
    }
    best.filter(|b| b.0 < 0.01).map(|b| b.1)
}

/// Pairs every actor of the given `.panim` files with its Skyrim stage.
fn paired(stages: &[(String, hkx::Clip)], files: &[String]) -> Vec<(String, panim::Panim, Vec<Option<usize>>)> {
    let mut out = Vec::new();
    for pf in files {
        let Ok(p) = std::fs::read(pf).map_err(|e| e.to_string()).and_then(|d| panim::parse(&d)) else { continue };
        let name = Path::new(pf).file_stem().unwrap().to_string_lossy().into_owned();
        let src: Vec<Option<usize>> = p
            .actors
            .iter()
            .map(|a| source_stage(stages, p.frames, a).and_then(|s| stages.iter().position(|x| std::ptr::eq(x, s))))
            .collect();
        out.push((name, p, src));
    }
    out
}

/// For every GTA track: which Skyrim rotation (bone relative to one of its ancestors) moves
/// the same way, pooled over all paired clips.
fn survey(args: &[String]) -> i32 {
    let Some(dir) = args.first() else { return 2 };
    let stages = load_stages(Path::new(dir));
    let pairs = paired(&stages, &args[1..]);
    // Every (ancestor, bone) pair of the Skyrim skeleton.
    let mut sky_pairs: Vec<(&str, &str)> = Vec::new();
    for (b, _) in skel::SKY_BONES {
        sky_pairs.push(("", b));
        let chain = skel::sky_chain(b);
        for anc in &chain[..chain.len() - 1] {
            sky_pairs.push((anc, b));
        }
    }
    for rig in 0..2u16 {
        println!("== rig {rig}");
        for (ti, gname) in skel::GTA_BONES.iter().enumerate() {
            let mut motion = 0.0f32;
            let mut score = vec![0.0f32; sky_pairs.len()];
            let mut n = 0;
            for (_, p, src) in &pairs {
                for (ai, actor) in p.actors.iter().enumerate() {
                    let (Some(si), true) = (src[ai], actor.rig_kind == rig) else { continue };
                    let Some(rot) = actor.tracks.get(ti).filter(|t| t.bone_hash == skel::joaat(gname)).and_then(|t| t.rot.as_ref()) else { continue };
                    let gs = signature(rot);
                    motion = motion.max(gs.iter().cloned().fold(0.0, f32::max));
                    for (pi, (anc, desc)) in sky_pairs.iter().enumerate() {
                        score[pi] += match skel::sky_relative(&stages[si].1, anc, desc) {
                            Some(r) => sig_dist(&gs, &signature(&r)),
                            None => 1e3,
                        };
                    }
                    n += 1;
                }
            }
            let mut order: Vec<usize> = (0..sky_pairs.len()).collect();
            order.sort_by(|a, b| score[*a].partial_cmp(&score[*b]).unwrap());
            let short = |s: &str| s.replace("NPC ", "").split(" [").next().unwrap_or("").to_string();
            let top: Vec<String> = order
                .iter()
                .take(3)
                .map(|&i| format!("{}<-{} {:.3}", short(sky_pairs[i].1), if sky_pairs[i].0.is_empty() { "actor".into() } else { short(sky_pairs[i].0) }, score[i] / n.max(1) as f32))
                .collect();
            println!("{gname:18} clips {n:2} motion {motion:6.2}  {}", top.join(" | "));
        }
    }
    0
}

/// Prints chosen tracks of both sides for a few frames: `dump <hkx dir> <file.panim>`.
fn dump(args: &[String]) -> i32 {
    let Some(dir) = args.first() else { return 2 };
    let stages = load_stages(Path::new(dir));
    let pairs = paired(&stages, &args[1..]);
    let gta = ["SKEL_ROOT", "SKEL_Pelvis", "SKEL_Spine_Root", "SKEL_Spine0", "SKEL_Spine1", "SKEL_Spine2", "SKEL_Spine3", "SKEL_Spine4", "SKEL_Spine5", "SKEL_Spine6", "SKEL_Neck0", "SKEL_Neck1", "SKEL_Neck2", "SKEL_Head", "SKEL_L_Finger10", "SKEL_L_Toe10"];
    let sky = [skel::ROOT, skel::COM, "NPC Pelvis [Pelv]", "NPC Spine [Spn0]", "NPC Spine1 [Spn1]", "NPC Spine2 [Spn2]", "NPC Neck [Neck]", "NPC Head [Head]"];
    for (name, p, src) in &pairs {
        for (ai, actor) in p.actors.iter().enumerate() {
            let Some(si) = src[ai] else { continue };
            println!("--- {name} actor{ai} rig {} <- {}  header offset ({:.3} {:.3} {:.3}) yaw {:.3}", actor.rig_kind, stages[si].0, actor.root_offset.x, actor.root_offset.y, actor.root_offset.z, actor.root_yaw);
            for f in [0usize, 45] {
                for g in gta {
                    let Some(t) = actor.tracks.iter().find(|t| t.bone_hash == skel::joaat(g)) else { continue };
                    let q = t.rot.as_ref().map(|r| r[f]).unwrap_or(Quat::IDENTITY);
                    let tr = t.trans.as_ref().map(|v| format!(" trans ({:8.4} {:8.4} {:8.4})", v[f].x, v[f].y, v[f].z)).unwrap_or_default();
                    println!("  f{f:3} {g:16} rot ({:7.4} {:7.4} {:7.4} {:7.4}){tr}", q.x, q.y, q.z, q.w);
                }
                for s in sky {
                    let Some(t) = stages[si].1.track(s) else { continue };
                    let (pos, q) = t[f];
                    let w = skel::sky_world(&stages[si].1, s).unwrap()[f];
                    println!("  f{f:3} {s:20} rot ({:7.4} {:7.4} {:7.4} {:7.4}) pos ({:8.3} {:8.3} {:8.3})  actor-space pos ({:8.3} {:8.3} {:8.3})", q.x, q.y, q.z, q.w, pos.x, pos.y, pos.z, w.0.x, w.0.y, w.0.z);
                }
            }
        }
    }
    0
}

/// Measures the bone constants on the given finished `.panim` files and checks them by
/// converting the same Skyrim stages again: `calibrate <hkx dir> <file.panim>...`.
fn calibrate(args: &[String]) -> i32 {
    let Some(dir) = args.first() else { return 2 };
    let stages = load_stages(Path::new(dir));
    let (files, write_to) = match args.iter().position(|a| a == "--write") {
        Some(i) => (&args[1..i], args.get(i + 1)),
        None => (&args[1..], None),
    };
    let pairs = paired(&stages, files);
    let mut rigs = [convert::Rig::default(), convert::Rig::default()];
    for rig_kind in 0..2u16 {
        let mut samples = Vec::new();
        for (_, p, src) in &pairs {
            for (ai, actor) in p.actors.iter().enumerate() {
                if let (Some(si), true) = (src[ai], actor.rig_kind == rig_kind) {
                    samples.push(convert::Sample { clip: &stages[si].1, actor });
                }
            }
        }
        println!("== rig {rig_kind}: {} actors", samples.len());
        let (rig, report) = convert::calibrate(&samples);
        for line in &report {
            println!("{line}");
        }
        for (name, p, src) in &pairs {
            for (ai, actor) in p.actors.iter().enumerate() {
                if let (Some(si), true) = (src[ai], actor.rig_kind == rig_kind) {
                    let made = convert::convert_actor(&stages[si].1, &rig, rig_kind);
                    let ((bone, deg), m) = convert::compare(&made, actor);
                    println!("  check {name} actor{ai}: worst bone {bone} {deg:.3} deg, root {m:.4} m");
                }
            }
        }
        rigs[rig_kind as usize] = rig;
    }
    if let Some(path) = write_to {
        if let Err(e) = std::fs::write(path, convert::save(&rigs)) {
            eprintln!("cannot write {path}: {e}");
            return 1;
        }
        println!("calibration written to {path}");
    }
    0
}

/// Mean, lowest and highest root height of every actor of the given `.panim` files (metres
/// above the ground the file was made for).
fn heights(files: &[String]) -> i32 {
    for pf in files {
        let Ok(p) = std::fs::read(pf).map_err(|e| e.to_string()).and_then(|d| panim::parse(&d)) else { continue };
        let name = Path::new(pf).file_stem().unwrap().to_string_lossy().into_owned();
        let mut line = format!("{name:24}");
        for a in &p.actors {
            let Some(t) = a.tracks.iter().find(|t| t.bone_hash == skel::joaat("SKEL_ROOT")).and_then(|t| t.trans.as_ref()) else { continue };
            let n = t.len() as f32;
            let mean = t.iter().map(|v| v.z).sum::<f32>() / n + 0.965;
            let (mx, my) = (t.iter().map(|v| v.x).sum::<f32>() / n, t.iter().map(|v| v.y).sum::<f32>() / n);
            line += &format!("  rig{} h {mean:6.3} xy ({mx:6.3} {my:6.3})", a.rig_kind);
        }
        println!("{line}");
    }
    0
}

struct SpecStage {
    id: String,
    label: String,
    dir: String,
    prefix: String,
    stage: u32,
    bend: f32,
}

/// Builds a pack from a spec file: `build <spec.txt> <calibration.txt> <Skyrim packs root> <out dir>`.
fn build(args: &[String]) -> i32 {
    let [spec_path, calib_path, src_root, out_dir] = args else {
        eprintln!("usage: skyrim-port build <spec.txt> <calibration.txt> <Skyrim packs root> <out dir>");
        return 2;
    };
    let rigs = match std::fs::read_to_string(calib_path).map_err(|e| e.to_string()).and_then(|t| convert::load(&t)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("calibration {calib_path}: {e}");
            return 1;
        }
    };
    let Ok(spec) = std::fs::read_to_string(spec_path) else {
        eprintln!("cannot read {spec_path}");
        return 1;
    };
    let (mut pack_id, mut pack_name, mut anchor) = (String::new(), String::new(), String::from("bed"));
    let mut dirs: Vec<(String, String)> = Vec::new();
    let mut list: Vec<SpecStage> = Vec::new();
    for line in spec.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(rest) = line.strip_prefix("pack ") {
            let p: Vec<&str> = rest.split('|').map(str::trim).collect();
            if p.len() != 3 {
                eprintln!("bad pack line: {line}");
                return 1;
            }
            (pack_id, pack_name, anchor) = (p[0].into(), p[1].into(), p[2].into());
        } else if let Some(rest) = line.strip_prefix("dir ") {
            let Some((k, v)) = rest.split_once('=') else {
                eprintln!("bad dir line: {line}");
                return 1;
            };
            dirs.push((k.trim().into(), v.trim().into()));
        } else {
            let p: Vec<&str> = line.split('|').map(str::trim).collect();
            let (Some(stage), Some(bend)) = (p.get(4).and_then(|s| s.parse().ok()), p.get(5).and_then(|s| s.parse().ok())) else {
                eprintln!("bad stage line: {line}");
                return 1;
            };
            list.push(SpecStage { id: p[0].into(), label: p[1].into(), dir: p[2].into(), prefix: p[3].into(), stage, bend });
        }
    }
    if pack_id.is_empty() || list.is_empty() {
        eprintln!("spec has no pack line or no stages");
        return 1;
    }
    let out = Path::new(out_dir);
    if let Err(e) = std::fs::create_dir_all(out) {
        eprintln!("cannot create {out_dir}: {e}");
        return 1;
    }
    let mut json = String::new();
    json += &format!("{{\n  \"id\": \"{pack_id}\",\n  \"name\": \"{}\",\n  \"version\": 1,\n  \"anchor_type\": \"{anchor}\",\n  \"stages\": [\n", pack_name.replace("%N", &list.len().to_string()));
    let mut failed = 0;
    for (n, st) in list.iter().enumerate() {
        let Some(dir) = dirs.iter().find(|d| d.0 == st.dir).map(|d| Path::new(src_root).join(&d.1)) else {
            eprintln!("{}: unknown dir '{}'", st.id, st.dir);
            return 1;
        };
        // Skyrim actor 1 is the woman (GTA actor 1), Skyrim actor 2 the man (GTA actor 0, Jason).
        let read = |actor: u32| -> Result<hkx::Clip, String> {
            let path = dir.join(format!("{}_A{actor}_S{}.hkx", st.prefix, st.stage));
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|d| hkx::parse(&d).map_err(|e| format!("{}: {e}", path.display())))
        };
        let (man, woman) = match (read(2), read(1)) {
            (Ok(m), Ok(w)) => (m, w),
            (m, w) => {
                for e in [m.err(), w.err()].into_iter().flatten() {
                    eprintln!("{}: {e}", st.id);
                }
                failed += 1;
                continue;
            }
        };
        if man.frames != woman.frames || (man.frame_duration - woman.frame_duration).abs() > 1e-6 {
            eprintln!("{}: the two actors differ in length ({} / {} frames)", st.id, man.frames, woman.frames);
            failed += 1;
            continue;
        }
        let actors = vec![convert::convert_actor(&man, &rigs[0], 0), convert::convert_actor(&woman, &rigs[1], 1)];
        let clip = panim::Panim { fps: 1.0 / man.frame_duration, frames: man.frames, looping: true, duration: man.duration, actors };
        let file = format!("{}.panim", st.id);
        let bytes = panim::write(&clip);
        // What was written must read back as the same clip.
        let ok = panim::parse(&bytes).is_ok_and(|p| p.frames == clip.frames && p.actors.len() == 2 && p.actors.iter().all(|a| a.tracks.len() == skel::GTA_BONES.len()));
        if !ok || std::fs::write(out.join(&file), &bytes).is_err() {
            eprintln!("{}: cannot write {file}", st.id);
            failed += 1;
            continue;
        }
        // Plausibility figures: how far apart the two hips are, how low each body gets.
        let s = rigs[0].scale;
        let hips = |c: &hkx::Clip| skel::sky_world(c, skel::COM).unwrap_or_default();
        let (hm, hw) = (hips(&man), hips(&woman));
        let dist: Vec<f32> = hm.iter().zip(&hw).map(|(a, b)| a.0.sub(b.0).len() * s).collect();
        let lowest = |c: &hkx::Clip| {
            skel::SKY_BONES
                .iter()
                .filter(|(b, _)| *b != skel::ROOT)
                .filter_map(|(b, _)| skel::sky_world(c, b))
                .flat_map(|v| v.into_iter().map(|x| x.0.z))
                .fold(f32::MAX, f32::min)
                * s
        };
        let mean_h = |v: &[(math::Vec3, Quat)]| v.iter().map(|x| x.0.z).sum::<f32>() / v.len().max(1) as f32 * s;
        let (z0, z1) = (convert::height_offset(0, mean_h(&hm)), convert::height_offset(1, mean_h(&hw)));
        println!(
            "{:34} {:3} frames {:5.2} s  hips apart {:.2}-{:.2} m  hip height man {:.2} woman {:.2}  lowest point man {:+.2} woman {:+.2}  lift {:+.3} / {:+.3}",
            st.id,
            clip.frames,
            clip.duration,
            dist.iter().cloned().fold(f32::MAX, f32::min),
            dist.iter().cloned().fold(0.0, f32::max),
            mean_h(&hm),
            mean_h(&hw),
            lowest(&man),
            lowest(&woman),
            z0,
            z1
        );
        json += &format!(
            "    {{\n      \"id\": \"{}\",\n      \"label\": \"{}\",\n      \"file\": \"{file}\",\n      \"loop\": true,\n      \"default_speed\": 1.0,\n      \"strip\": \"full\",\n      \"actor0_offset\": [0.0, 0.0, {z0}],\n      \"actor1_offset\": [0.0, 0.0, {z1}],\n      \"penis_bend_deg\": {:.1}\n    }}{}\n",
            st.id,
            st.label,
            st.bend,
            if n + 1 == list.len() { "" } else { "," }
        );
    }
    json += "  ]\n}\n";
    if failed > 0 {
        eprintln!("{failed} stage(s) failed, pack.json not written");
        return 1;
    }
    if let Err(e) = std::fs::write(out.join("pack.json"), json) {
        eprintln!("cannot write pack.json: {e}");
        return 1;
    }
    println!("{} positions written to {}", list.len(), out.display());
    0
}

/// Posture figures of one Skyrim actor, in metres at GTA scale: (mean, lowest, highest) hip
/// height, lowest point of the body, mean hip place (x, y) and how far the hips wander from it.
fn posture(c: &hkx::Clip, s: f32) -> Option<((f32, f32, f32), f32, (f32, f32), f32)> {
    let hips = skel::sky_world(c, skel::COM)?;
    let n = hips.len().max(1) as f32;
    let z: Vec<f32> = hips.iter().map(|h| h.0.z * s).collect();
    let mean_h = z.iter().sum::<f32>() / n;
    let (mx, my) = (hips.iter().map(|h| h.0.x * s).sum::<f32>() / n, hips.iter().map(|h| h.0.y * s).sum::<f32>() / n);
    let drift = hips.iter().map(|h| ((h.0.x * s - mx).powi(2) + (h.0.y * s - my).powi(2)).sqrt()).fold(0.0, f32::max);
    let lowest = skel::SKY_BONES
        .iter()
        .filter(|(b, _)| *b != skel::ROOT)
        .filter_map(|(b, _)| skel::sky_world(c, b))
        .flat_map(|v| v.into_iter().map(|x| x.0.z))
        .fold(f32::MAX, f32::min)
        * s;
    Some(((mean_h, z.iter().cloned().fold(f32::MAX, f32::min), z.iter().cloned().fold(f32::MIN, f32::max)), lowest, (mx, my), drift))
}

/// `solo-survey <calibration.txt> <file.hkx>...`: is a one-actor stage standing, and does it stay
/// in place? (Standing: hips near 0.9 m, lowest point near the floor.)
fn solo_survey(args: &[String]) -> i32 {
    let Some((calib_path, files)) = args.split_first() else {
        eprintln!("usage: skyrim-port solo-survey <calibration.txt> <file.hkx>...");
        return 2;
    };
    let rigs = match std::fs::read_to_string(calib_path).map_err(|e| e.to_string()).and_then(|t| convert::load(&t)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("calibration {calib_path}: {e}");
            return 1;
        }
    };
    for f in files {
        let name = Path::new(f).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match std::fs::read(f).map_err(|e| e.to_string()).and_then(|d| hkx::parse(&d)) {
            Ok(c) => match posture(&c, rigs[1].scale) {
                Some(((mean, lo, hi), lowest, (mx, my), drift)) => {
                    // Where the hands are, seen from the hips (right, forward, up; metres): mean over the clip.
                    let hips = skel::sky_world(&c, skel::COM).unwrap_or_default();
                    let hand = |bone: &str| -> String {
                        let Some(h) = skel::sky_world(&c, bone) else { return "?".into() };
                        let n = h.len().max(1) as f32;
                        let mut acc = math::Vec3::ZERO;
                        // Actor space (x, y on the floor, z up); compare with the toes for "in front".
                        for (p, hip) in h.iter().zip(&hips) {
                            acc = acc.add(p.0.sub(hip.0));
                        }
                        let s = rigs[1].scale;
                        format!("({:+.2} {:+.2} {:+.2})", acc.x / n * s, acc.y / n * s, acc.z / n * s)
                    };
                    println!(
                        "{name:40} {:4} frames {:5.2} s  hip height {mean:.2} ({lo:.2}-{hi:.2})  lowest point {lowest:+.2}  place ({mx:+.2} {my:+.2})  drift {drift:.2}  hands L {} R {}  toes L {} R {}  head {}",
                        c.frames,
                        c.duration,
                        hand("NPC L Hand [LHnd]"),
                        hand("NPC R Hand [RHnd]"),
                        hand("NPC L Toe0 [LToe]"),
                        hand("NPC R Toe0 [RToe]"),
                        hand("NPC Head [Head]")
                    )
                }
                None => println!("{name:40} no hip track"),
            },
            Err(e) => println!("{name:40} unreadable: {e}"),
        }
    }
    0
}

/// Builds one-woman animations from a spec: `solo <spec.txt> <calibration.txt> <Skyrim packs root> <out dir>`.
/// Spec lines: `dir key = path` and `id | label | dir | prefix | stage`. Each stage becomes
/// `<id>.panim` with ONE actor (the woman's rig). Her mean place is moved onto the spot she stands
/// on and the standing-height correction of the pair packs is stored in the actor's root offset,
/// so the file needs no pack.json. `labels.txt` lists `id | label` for the mod's log and HUD.
fn solo(args: &[String]) -> i32 {
    let [spec_path, calib_path, src_root, out_dir] = args else {
        eprintln!("usage: skyrim-port solo <spec.txt> <calibration.txt> <Skyrim packs root> <out dir>");
        return 2;
    };
    let rigs = match std::fs::read_to_string(calib_path).map_err(|e| e.to_string()).and_then(|t| convert::load(&t)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("calibration {calib_path}: {e}");
            return 1;
        }
    };
    let Ok(spec) = std::fs::read_to_string(spec_path) else {
        eprintln!("cannot read {spec_path}");
        return 1;
    };
    let mut dirs: Vec<(String, String)> = Vec::new();
    let mut list: Vec<(String, String, String, String, u32)> = Vec::new();
    for line in spec.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(rest) = line.strip_prefix("dir ") {
            let Some((k, v)) = rest.split_once('=') else {
                eprintln!("bad dir line: {line}");
                return 1;
            };
            dirs.push((k.trim().into(), v.trim().into()));
        } else {
            let p: Vec<&str> = line.split('|').map(str::trim).collect();
            let Some(stage) = p.get(4).and_then(|s| s.parse().ok()) else {
                eprintln!("bad stage line: {line}");
                return 1;
            };
            list.push((p[0].into(), p[1].into(), p[2].into(), p[3].into(), stage));
        }
    }
    if list.is_empty() {
        eprintln!("spec has no stages");
        return 1;
    }
    let out = Path::new(out_dir);
    if let Err(e) = std::fs::create_dir_all(out) {
        eprintln!("cannot create {out_dir}: {e}");
        return 1;
    }
    let mut labels = String::new();
    for (id, label, dir_key, prefix, stage) in &list {
        let Some(dir) = dirs.iter().find(|d| &d.0 == dir_key).map(|d| Path::new(src_root).join(&d.1)) else {
            eprintln!("{id}: unknown dir '{dir_key}'");
            return 1;
        };
        let path = dir.join(format!("{prefix}_A1_S{stage}.hkx"));
        let woman = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| hkx::parse(&d)) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{id}: {}: {e}", path.display());
                return 1;
            }
        };
        let Some(((mean_h, lo_h, hi_h), lowest, (mx, my), drift)) = posture(&woman, rigs[1].scale) else {
            eprintln!("{id}: no hip track");
            return 1;
        };
        let mut actor = convert::convert_actor(&woman, &rigs[1], 1);
        // `root_translation` mirrors x and y, so her mean place in the file is (-mx, -my).
        actor.root_offset = math::Vec3::new(mx, my, convert::height_offset(1, mean_h));
        let clip = panim::Panim { fps: 1.0 / woman.frame_duration, frames: woman.frames, looping: true, duration: woman.duration, actors: vec![actor] };
        let bytes = panim::write(&clip);
        let ok = panim::parse(&bytes).is_ok_and(|p| p.frames == clip.frames && p.actors.len() == 1 && p.actors[0].tracks.len() == skel::GTA_BONES.len());
        let file = format!("{id}.panim");
        if !ok || std::fs::write(out.join(&file), &bytes).is_err() {
            eprintln!("{id}: cannot write {file}");
            return 1;
        }
        println!(
            "{id:28} {:3} frames {:5.2} s  hip height {mean_h:.2} ({lo_h:.2}-{hi_h:.2})  lowest point {lowest:+.2}  drift {drift:.2}  offset ({mx:+.3} {my:+.3} {:+.3})",
            clip.frames,
            clip.duration,
            clip.actors[0].root_offset.z
        );
        labels += &format!("{id} | {label}\n");
    }
    if let Err(e) = std::fs::write(out.join("labels.txt"), labels) {
        eprintln!("cannot write labels.txt: {e}");
        return 1;
    }
    println!("{} solo animations written to {}", list.len(), out.display());
    0
}

/// Every `.hkx` below `dir` whose path names the human skeleton folder (`character`).
fn human_hkx(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            human_hkx(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hkx")) && p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("character")) {
            out.push(p);
        }
    }
}

/// Mean angle (degrees) between two poses over the bones that carry a pose.
fn pose_distance(a: &[Quat], b: &[Quat]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x.angle_to(*y)).sum::<f32>() / a.len().max(1) as f32
}

const POSE_BONES: [&str; 17] = [
    "SKEL_ROOT", "SKEL_Pelvis", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_Spine_Root", "SKEL_Spine1", "SKEL_Spine3",
    "SKEL_L_Clavicle", "SKEL_L_UpperArm", "SKEL_L_ForeArm", "SKEL_R_Clavicle", "SKEL_R_UpperArm", "SKEL_R_ForeArm", "SKEL_Neck0", "SKEL_Head",
];

fn pose_of(actor: &panim::Actor, frame: usize) -> Vec<Quat> {
    POSE_BONES
        .iter()
        .map(|b| actor.tracks.iter().find(|t| t.bone_hash == skel::joaat(b)).and_then(|t| t.rot.as_ref()).map_or(Quat::IDENTITY, |r| r[frame.min(r.len() - 1)]))
        .collect()
}

/// For every actor of every finished `.panim`: the Skyrim stage it was made from (same motion),
/// or else the stage whose pose is closest. Tells which animations a setup already has.
fn present(args: &[String]) -> i32 {
    let (Some(calib), Some(root)) = (args.first(), args.get(1)) else { return 2 };
    let Ok(rigs) = std::fs::read_to_string(calib).map_err(|e| e.to_string()).and_then(|t| convert::load(&t)) else {
        eprintln!("cannot read calibration {calib}");
        return 1;
    };
    let mut files = Vec::new();
    human_hkx(Path::new(root), &mut files);
    files.sort();
    // Per stage: name, clip, converted poses (every 6th frame) for both rigs.
    struct Stage {
        name: String,
        clip: hkx::Clip,
        poses: [Vec<Vec<Quat>>; 2],
    }
    let mut stages = Vec::new();
    for f in &files {
        let Ok(clip) = std::fs::read(f).map_err(|e| e.to_string()).and_then(|d| hkx::parse(&d)) else { continue };
        if HINGES.iter().any(|h| clip.track(h).is_none()) {
            continue;
        }
        let poses = [0u16, 1].map(|rk| {
            let actor = convert::convert_actor(&clip, &rigs[rk as usize], rk);
            (0..clip.frames).step_by(6).map(|fr| pose_of(&actor, fr)).collect::<Vec<_>>()
        });
        stages.push(Stage { name: f.file_stem().unwrap().to_string_lossy().into_owned(), clip, poses });
    }
    println!("{} human stage files", stages.len());
    for pf in &args[2..] {
        let Ok(p) = std::fs::read(pf).map_err(|e| e.to_string()).and_then(|d| panim::parse(&d)) else { continue };
        let path = Path::new(pf);
        let name = format!("{}/{}", path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path.file_stem().unwrap().to_string_lossy());
        for (ai, actor) in p.actors.iter().enumerate() {
            // An exact port: a stage of the same length that starts in the same pose.
            let rk0 = (actor.rig_kind as usize).min(1);
            let first = pose_of(actor, 0);
            let mut exact: Option<(f32, &str)> = None;
            for st in stages.iter().filter(|s| s.clip.frames == p.frames) {
                let d = pose_distance(&first, &st.poses[rk0][0]);
                if exact.is_none_or(|e| d < e.0) {
                    exact = Some((d, &st.name));
                }
            }
            // Closest pose: frame 0 and the middle frame against every sampled frame of every stage.
            let rk = (actor.rig_kind as usize).min(1);
            let mine = [pose_of(actor, 0), pose_of(actor, p.frames / 2)];
            let mut near: Option<(f32, &str)> = None;
            for st in &stages {
                let d: f32 = mine.iter().map(|m| st.poses[rk].iter().map(|q| pose_distance(m, q)).fold(f32::MAX, f32::min)).sum::<f32>() / 2.0;
                if near.is_none_or(|n| d < n.0) {
                    near = Some((d, &st.name));
                }
            }
            let (ed, en) = exact.unwrap_or((f32::MAX, "-"));
            let (nd, nn) = near.unwrap_or((f32::MAX, "-"));
            let verdict = if ed < 0.6 { format!("IS {en}") } else if nd < 3.0 { format!("LIKE {nn} ({nd:.1} deg)") } else { format!("none (closest {nn} {nd:.1} deg)") };
            println!("{name:44} actor{ai} rig{} {} frames: {verdict}", actor.rig_kind, p.frames);
        }
    }
    0
}

/// What a position looks like, whatever way the pair faces: both bodies' poses, how each body
/// is tilted against gravity and how the two are turned towards each other.
struct Look {
    bones: [Vec<Quat>; 2],
    up: [math::Vec3; 2],
    rel: Quat,
}

fn look_of(actors: &[panim::Actor], frame: usize) -> Look {
    let root = |a: &panim::Actor| pose_of(a, frame)[0];
    let (r0, r1) = (root(&actors[0]), root(&actors[1]));
    let up = math::Vec3::new(0.0, 0.0, 1.0);
    Look {
        bones: [pose_of(&actors[0], frame)[1..].to_vec(), pose_of(&actors[1], frame)[1..].to_vec()],
        up: [r0.conj().rotate(up), r1.conj().rotate(up)],
        rel: r0.conj().mul(r1),
    }
}

fn vec_angle(a: math::Vec3, b: math::Vec3) -> f32 {
    let d = (a.x * b.x + a.y * b.y + a.z * b.z) / (a.len() * b.len()).max(1e-9);
    d.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Difference of two looks in degrees (0 = the same position).
fn look_distance(a: &Look, b: &Look) -> f32 {
    0.3 * pose_distance(&a.bones[0], &b.bones[0])
        + 0.3 * pose_distance(&a.bones[1], &b.bones[1])
        + 0.125 * vec_angle(a.up[0], b.up[0])
        + 0.125 * vec_angle(a.up[1], b.up[1])
        + 0.15 * a.rel.angle_to(b.rel)
}

/// Ranks candidate animations by how different they look from the finished positions (and from
/// the candidates picked before them): `novel <calibration> <spec with dir lines> <root>
/// <candidates.txt> <file.panim>...`. Candidate lines: `name | tags | dir key | prefix | stages`.
fn novel(args: &[String]) -> i32 {
    let [calib, spec, root, cands, existing @ ..] = args else { return 2 };
    let Ok(rigs) = std::fs::read_to_string(calib).map_err(|e| e.to_string()).and_then(|t| convert::load(&t)) else { return 1 };
    let dirs: Vec<(String, String)> = std::fs::read_to_string(spec)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("dir ")?.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    // Looks of every finished position (every 6th frame).
    let mut have: Vec<(String, Vec<Look>)> = Vec::new();
    for pf in existing {
        let Ok(p) = std::fs::read(pf).map_err(|e| e.to_string()).and_then(|d| panim::parse(&d)) else { continue };
        if p.actors.len() != 2 {
            continue;
        }
        let path = Path::new(pf);
        let name = format!("{}/{}", path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path.file_stem().unwrap().to_string_lossy());
        have.push((name, (0..p.frames).step_by(6).map(|f| look_of(&p.actors, f)).collect()));
    }
    // Candidates: the middle stage of each animation.
    struct Cand {
        name: String,
        key: String,
        prefix: String,
        stage: usize,
        looks: Vec<Look>,
        secs: f32,
    }
    let mut list = Vec::new();
    for line in std::fs::read_to_string(cands).unwrap_or_default().lines() {
        let p: Vec<&str> = line.split('|').map(str::trim).collect();
        let (Some(dir), Some(n)) = (p.get(2).and_then(|k| dirs.iter().find(|d| d.0 == *k)), p.get(4).and_then(|s| s.parse::<usize>().ok())) else { continue };
        let stage = n.div_ceil(2).max(1);
        let read = |actor: u32| {
            let path = Path::new(root).join(&dir.1).join(format!("{}_A{actor}_S{stage}.hkx", p[3]));
            std::fs::read(&path).ok().and_then(|d| hkx::parse(&d).ok())
        };
        let (Some(man), Some(woman)) = (read(2), read(1)) else {
            println!("skipped (file missing or unreadable): {}", p[0]);
            continue;
        };
        if man.frames != woman.frames {
            println!("skipped (actors differ in length): {}", p[0]);
            continue;
        }
        let actors = [convert::convert_actor(&man, &rigs[0], 0), convert::convert_actor(&woman, &rigs[1], 1)];
        let looks = (0..man.frames).step_by(6).map(|f| look_of(&actors, f)).collect();
        list.push(Cand { name: p[0].to_string(), key: p[2].to_string(), prefix: p[3].to_string(), stage, looks, secs: man.duration });
    }
    println!("{} finished positions, {} candidates", have.len(), list.len());
    let nearest = |c: &Cand, have: &[(String, Vec<Look>)]| -> (f32, String) {
        let mid = &c.looks[c.looks.len() / 2];
        let mut best = (f32::MAX, String::new());
        for (name, looks) in have {
            let d = looks.iter().map(|l| look_distance(mid, l)).fold(f32::MAX, f32::min);
            if d < best.0 {
                best = (d, name.clone());
            }
        }
        best
    };
    // Each round: the candidate that is farthest from everything there is so far.
    let mut rank = 0;
    while !list.is_empty() {
        let scored: Vec<(f32, String)> = list.iter().map(|c| nearest(c, &have)).collect();
        let i = (0..list.len()).max_by(|a, b| scored[*a].0.partial_cmp(&scored[*b].0).unwrap()).unwrap();
        let c = list.remove(i);
        rank += 1;
        println!("{rank:3} {:5.1} deg  {:44} {:8} {:22} S{}  {:4.1} s   nearest: {}", scored[i].0, c.name, c.key, c.prefix, c.stage, c.secs, scored[i].1);
        have.push((format!("(picked) {}", c.name), c.looks));
    }
    0
}
