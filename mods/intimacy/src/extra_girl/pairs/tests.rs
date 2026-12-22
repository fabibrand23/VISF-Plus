use super::*;
use crate::{
    gamepad::*,
    keybinds::{Bindings, PadAction as P},
};

#[test]
fn own_scene_always_has_priority_even_during_booking_transitions() {
    for state in [
        MainForExtra::None,
        MainForExtra::Waiting(1),
        MainForExtra::Following(1),
        MainForExtra::InScene(1),
        MainForExtra::Leaving,
    ] {
        assert!(!controls_available(state, true));
        assert_eq!(controls_available(state, false), matches!(state, MainForExtra::Following(_)));
    }
}

#[test]
fn the_nearer_dancer_takes_focus_from_a_booked_companion() {
    assert!(pair_has_priority(1.0, Some(1.8)));
    assert!(pair_has_priority(1.0, Some(1.0)));
    assert!(!pair_has_priority(1.8, Some(1.0)));
    assert!(pair_has_priority(RANGE, None));
    assert!(!pair_has_priority(RANGE + 0.1, None));
}

#[test]
fn only_explicit_entry_edits_and_exit_never_stops_the_pair() {
    let pair = Target {
        slot: 2,
        handle: 17,
        action: Phase::Playing.action(),
    };
    assert!(command(pair, false, false, false).is_none());
    let edit = command(pair, false, true, false).unwrap();
    assert_eq!(edit.action, Action::Edit);
    assert!(valid_request(Some(pair), edit));
    let editing = Target {
        action: Action::Exit,
        ..pair
    };
    assert!(command(editing, true, false, false).is_none());
    assert_eq!(command(editing, false, false, true), Some(editing));
    assert_ne!(command(pair, true, false, false).unwrap().action, Action::Exit);
    assert_eq!(command(pair, true, false, false).unwrap().action, Action::Stop);
    assert!(command(pair, false, false, true).is_none());
    assert!(!valid_request(Some(editing), pair));
}

#[test]
fn cast_change_routes_only_to_the_open_pair_editor_and_wraps_the_roster() {
    let editor = Target {
        slot: 2,
        handle: 17,
        action: Action::Exit,
    };
    for action in [Action::ChangeWoman, Action::ChangeMan] {
        let request = Target { action, ..editor };
        assert!(valid_request(Some(editor), request));
        assert!(!valid_request(Some(Target { slot: 1, ..editor }), request));
        assert!(!valid_request(
            Some(Target {
                action: Action::Stop,
                ..editor
            }),
            request
        ));
    }
    for count in [fappages::AD_COUNT, fappages::MALE_AD_COUNT] {
        assert_eq!(next_cast_index(count, None), 0);
        assert_eq!(next_cast_index(count, Some(0)), 1);
        assert_eq!(next_cast_index(count, Some(count - 1)), 0);
    }
}

#[test]
fn arrived_guests_require_explicit_start_and_can_leave_before_playing() {
    let approaching = Target {
        slot: 2,
        handle: 17,
        action: Phase::Coming(500).action(),
    };
    let following = Target {
        action: Phase::Following.action(),
        ..approaching
    };
    assert_eq!(following.action, Action::Start);
    assert!(command(following, false, false, false).is_none());
    assert_eq!(command(following, true, false, false), Some(following));

    let dismiss = command(following, false, true, false).unwrap();
    assert_eq!(dismiss.action, Action::DismissGuest);
    assert!(valid_request(Some(following), dismiss));
    assert!(!valid_request(Some(approaching), following));
    assert!(!valid_request(Some(approaching), dismiss));
    let playing = Target {
        action: Phase::Playing.action(),
        ..following
    };
    assert!(!valid_request(Some(playing), dismiss));
}

#[test]
fn walking_between_two_dancers_or_reusing_a_slot_discards_stale_input() {
    let t = Target {
        slot: 1,
        handle: 34,
        action: Action::Stop,
    };
    for stale in [
        None,
        Some(Target { slot: 2, ..t }),
        Some(Target { handle: 35, ..t }),
        Some(Target {
            action: Action::Invite,
            ..t
        }),
    ] {
        assert!(!valid_request(stale, t));
        assert!(!valid_request(
            stale,
            Target {
                action: Action::Edit,
                ..t
            }
        ));
    }
    for phase in [Phase::Loading, Phase::Coming(500)] {
        assert!(phase.paired());
        assert_eq!(phase.action(), Action::Cancel);
        assert!(
            command(
                Target {
                    action: phase.action(),
                    ..t
                },
                false,
                true,
                false
            )
            .is_none()
        );
    }
    {
        let phase = Phase::Leaving(500);
        assert!(!phase.paired());
        assert_eq!(phase.action(), Action::Invite);
    }
}

#[test]
fn legacy_ini_preserves_stage_controls_and_new_buttons_fire_only_once() {
    let b = Bindings::parse_ini("preset = custom\npad_next_stage = RB+RT\npad_prev_stage = LB+LT\n");
    assert_eq!(b.get_pad(P::NextStage).format_ini(), "RB+RT");
    assert_eq!(b.get_pad(P::PrevStage).format_ini(), "LB+LT");
    for (action, modifier, key) in [(P::PairToggle, 0, BTN_X), (P::PairEdit, BTN_RB, BTN_RTHUMB)] {
        let v = b.get_pad(action);
        assert_eq!((v.modifier, v.button), (modifier, key));
        for other in [
            P::QuickStart,
            P::CallHere,
            P::TeleportToPartner,
            P::SendHome,
            P::SpendTime,
            P::EndScene,
        ] {
            assert_ne!(v, b.get_pad(other));
        }
        let pressed =
            |old, new| PadState::from_masks(old, new).bind_pressed_ex(v.modifier, v.button, b.freeroam_used_pad_modifiers());
        assert!(pressed(modifier, key | modifier));
        assert!(!pressed(key | modifier, key | modifier));
        assert_eq!(pressed(0, key), modifier == 0);
        if modifier == 0 {
            // LB + X (Send Home, next pack) and RB + X never call anybody.
            for held in [BTN_LB, BTN_RB] {
                assert!(!pressed(held, held | key));
            }
        }
    }
    let custom = Bindings::parse_ini("pad_pair_toggle = RB+Back\npad_pair_edit = LB+R3");
    let again = Bindings::parse_ini(&custom.to_ini());
    assert_eq!(again.get_pad(P::PairToggle).format_ini(), "RB+Back");
    assert_eq!(again.get_pad(P::PairEdit).format_ini(), "LB+R3");
}

#[test]
fn holding_send_home_does_not_transfer_to_another_dancer() {
    let a = Target {
        slot: 1,
        handle: 10,
        action: Action::Invite,
    };
    let b = Target {
        slot: 2,
        handle: 20,
        ..a
    };
    let bind = Bindings::parse_ini("").group_dismiss();
    let chord = bind.modifier | bind.button;
    let pressed = PadState::from_masks(bind.modifier, chord);
    let held = PadState::from_masks(chord, chord);
    let (fired, hold) = step_dismiss_hold(Some(a), None, &pressed, bind, 100);
    assert!(!fired);
    assert!(step_dismiss_hold(Some(a), hold, &held, bind, 800).0);
    assert_eq!(step_dismiss_hold(Some(b), hold, &held, bind, 800), (false, None));
    let action = Target {
        action: Action::SendDancerHome,
        ..a
    };
    assert!(valid_request(Some(a), action));
    assert!(!valid_request(Some(b), action));
    assert!(!valid_request(
        Some(Target {
            action: Action::Exit,
            ..a
        }),
        action
    ));
}

#[test]
fn group_dismiss_requires_a_new_continuous_hold_near_the_prompt() {
    let b = Bindings::parse_ini("pad_send_home = X");
    let group = b.group_dismiss();
    assert_eq!(group.format_ini(), "LB+X");
    let both = BTN_LB | BTN_X;
    let step = |available, old, new, since, now| {
        crate::group_dismiss_step(available, &PadState::from_masks(old, new), group, since, now)
    };
    assert_eq!(step(true, 0, BTN_X, 0, 1), (false, 0));
    assert_eq!(step(true, BTN_X, BTN_X, 0, 1000), (false, 0));
    assert_eq!(step(true, 0, both, 0, 10), (false, 10));
    assert_eq!(step(true, both, both, 10, 709), (false, 10));
    assert_eq!(step(false, both, both, 10, 710), (false, 0));
    assert_eq!(step(true, both, both, 0, 800), (false, 0));
    assert_eq!(step(true, both, BTN_X, 10, 710), (false, 0));
    assert_eq!(step(true, both, both, 10, 710), (true, u64::MAX));
    assert_eq!(step(true, both, both, u64::MAX, 900), (false, u64::MAX));
    assert_eq!(
        Bindings::parse_ini("pad_send_home = LT+X").group_dismiss().format_ini(),
        "LT+X"
    );
}

#[test]
fn free_dpad_adjusts_angle_without_changing_height_or_speed() {
    let b = Bindings::parse_ini("pad_erect_up = None\npad_erect_down = None");
    for (a, button) in [(P::ErectUp, BTN_DPAD_UP), (P::ErectDown, BTN_DPAD_DOWN)] {
        let v = b.pair_angle(a);
        assert_eq!(v.button, button);
        for m in [0, BTN_LB, BTN_RB] {
            assert_eq!(
                PadState::from_masks(m, button | m).bind_pressed_ex(v.modifier, v.button, b.scene_used_pad_modifiers()),
                m == 0
            );
        }
    }
    assert_eq!(
        Bindings::parse_ini("pad_erect_up = LT+Y").pair_angle(P::ErectUp).format_ini(),
        "LT+Y"
    );
    assert_eq!(
        Bindings::parse_ini("pad_next_stage = DpadUp").pair_angle(P::ErectUp).button,
        0
    );
    assert_eq!(skeleton::stepped_bend(-35., -5.), -35.);
    assert_eq!(skeleton::stepped_bend(0., 5.), 5.);
    assert_eq!(skeleton::stepped_bend(45., 5.), 45.);
}

#[test]
fn distant_pair_audio_stays_muted_even_with_a_stale_camera_or_distance_volume_off() {
    let source = Vec3::ZERO;
    let at = |m| Some(Vec3::new(m, 0., 0.));
    for setting in [true, false] {
        assert_eq!(audio_at(source, at(0.), at(1.), setting).1, 1.);
        assert!(audio_at(source, at(0.), at(35.), setting).1 < 1.);
        assert_eq!(audio_at(source, at(0.), at(40.), setting), (Some(40.), 0.));
        assert_eq!(audio_at(source, at(0.), at(450.), setting), (Some(450.), 0.));
        assert_eq!(audio_at(source, at(0.), None, setting).1, 0.);
    }
}

#[test]
fn native_sync_tracks_rotation_and_accumulated_small_moves() {
    let origin = (Vec3::ZERO, 0.);
    assert!(needs_sync(None, origin));
    assert!(!needs_sync(Some(origin), origin));
    assert!(needs_sync(Some(origin), (Vec3::ZERO, 0.1)));
    assert!(!needs_sync(Some(origin), (Vec3::new(0.001, 0., 0.), 0.)));
    assert!(needs_sync(Some(origin), (Vec3::new(0.003, 0., 0.), 0.)));
}

#[test]
fn leaving_man_is_removed_at_goal_or_on_timeout() {
    assert!(!Phase::Leaving(8000).paired());
    assert!(still_leaving(2.7, 100, 8000));
    assert!(!still_leaving(0.6, 200, 8000));
    assert!(!still_leaving(2.7, 8000, 8000));
}

#[test]
fn pair_clothes_use_the_main_scene_bindings() {
    let b = Bindings::parse_ini("preset = custom\npad_next_stage = RB+RT\npad_prev_stage = LB+LT");
    for ((_, _, a), button) in crate::CLOTHES_BINDS.into_iter().zip([BTN_Y, BTN_A, BTN_X, BTN_B]) {
        let v = b.get_pad(a);
        assert_eq!((v.modifier, v.button), (BTN_RB, button));
        assert_ne!(v, b.get_pad(P::EndScene));
        assert_ne!(v, b.get_pad(P::NextPack));
    }
}

#[test]
fn all_pairs_and_solo_dancers_use_distinct_skeletons_and_voice_channels() {
    use std::collections::HashSet;
    let mut ids = HashSet::new();
    let mut channels = HashSet::from([scene_sfx::CH_PHRASE, scene_sfx::CH_SMOKE]);
    for i in 0..MAX_GIRLS {
        for j in 0..2 {
            let idx = skeleton::pair_base(i) + j;
            assert!(idx >= MAX_GIRLS && idx < skeleton::POSE_SLOTS && ids.insert(idx));
        }
        assert!(super::super::solo_channel(i) < 32 && channels.insert(super::super::solo_channel(i)));
        assert!(channel(i) < 32 && channels.insert(channel(i)));
    }
    assert_eq!(ids.len(), 2 * MAX_GIRLS);
}

#[test]
fn invited_profiles_are_from_lucias_escort_list() {
    for i in 0..fappages::MALE_AD_COUNT {
        let guest = fappages::invited_man(i);
        assert_eq!(guest.model_key, fappages::FAPPAGES_MALE_ADS[i].model_key);
        assert_eq!(guest.display_name, fappages::FAPPAGES_MALE_ADS[i].display_name);
        assert!(guest.is_male() && !guest.is_paying_client);
        assert_eq!(guest.model_key, fappages::invited_man(i + fappages::MALE_AD_COUNT).model_key);
    }
}

#[test]
fn rotate_both_actors_about_the_anchor_but_nudge_only_the_chosen_one() {
    let mut align = Alignment::default();
    align.root = [(Vec3::new(1., 0., 0.), 0.), (Vec3::new(-1., 0., 0.), 1.)];
    align.lift = 0.2;
    let pos = Vec3::new(10., 10., 1.);
    let yaw = std::f32::consts::FRAC_PI_2;
    let before = align.world(pos, yaw);
    assert!(before[0].0.dist(Vec3::new(10., 11., 1.2)) < 0.0001);
    assert!(before[1].0.dist(Vec3::new(10., 9., 1.2)) < 0.0001);
    align.adjustment[1] = (Vec3::new(0.5, 0., 0.), 0.5);
    let after = align.world(pos, yaw);
    assert_eq!(after[0], before[0]);
    assert!(after[1].0.dist(Vec3::new(10., 9.5, 1.2)) < 0.0001);
    assert!((after[1].1 - yaw - 1.5).abs() < 0.0001);
}

#[test]
fn all_real_stages_cycle_forward_and_backward_without_the_synthetic_pack_twice() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("packs");
    let mut packs: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("pack.json").is_file())
        .map(|p| pack::load_pack_dir(&p).unwrap())
        .collect();
    let count: usize = packs.iter().map(|p| p.stages.len()).sum();
    // 142 positions ship; the two Skyrim packs (37 more) are converted locally (tools/skyrim-port).
    assert!(count == 142 || count == 179, "{count}");
    let start = select(&packs, None, true, 0, false).unwrap();
    let mut at = start;
    let mut seen = std::collections::HashSet::new();
    assert!(pack::sync_merged_pack(&mut packs, true));
    for _ in 0..count {
        assert!(seen.insert(at));
        let stage = &packs[at.0].stages[at.1];
        assert!(stage.clip.actors.len() >= 2);
        assert!(skeleton::compute_stage_floor_lift_z(&stage.clip.actors).is_finite());
        let next = select(&packs, Some(at), true, 1, false).unwrap();
        assert_eq!(select(&packs, Some(next), true, -1, false), Some(at));
        at = next;
    }
    assert_eq!(at, start);
    let skip = select(&packs, Some(start), true, 1, true).unwrap();
    assert_ne!(skip.0, start.0);
    assert_eq!(skip.1, 0);
    for _ in 0..count {
        at = select(&packs, Some(at), false, 1, false).unwrap();
        assert!(crate::pack_matches_anchor(&packs[at.0], None));
    }
}
