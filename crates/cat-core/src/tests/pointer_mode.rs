use super::*;

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[test]
fn cursor_mode_defaults_to_follow_and_roundtrips_toml() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Wrap {
        cursor_mode: CursorMode,
    }
    assert_eq!(CursorMode::default(), CursorMode::Follow);
    assert_eq!(
        toml::to_string(&Wrap {
            cursor_mode: CursorMode::default()
        })
        .unwrap(),
        "cursor_mode = \"follow\"
"
    );
    let parsed: Wrap = toml::from_str(
        "cursor_mode = \"replace\"
",
    )
    .unwrap();
    assert_eq!(parsed.cursor_mode, CursorMode::Replace);
    assert_eq!(
        toml::to_string(&parsed).unwrap(),
        "cursor_mode = \"replace\"
"
    );
}

#[test]
fn pointer_effects_hide_system_cursor_only_with_always_dot_and_supported_platform() {
    let follow = PointerEffects::from_inputs(CursorMode::Follow, true, DotMode::Always, true);
    assert!(!follow.mode_active && !follow.hide_system_cursor);

    for dot_mode in [DotMode::Off, DotMode::Smart] {
        let e = PointerEffects::from_inputs(CursorMode::Replace, true, dot_mode, true);
        assert!(e.mode_active && !e.hide_system_cursor);
    }

    let active = PointerEffects::from_inputs(CursorMode::Replace, true, DotMode::Always, true);
    assert!(active.mode_active && active.hide_system_cursor);

    let cat_hidden = PointerEffects::from_inputs(CursorMode::Replace, false, DotMode::Always, true);
    assert!(!cat_hidden.mode_active && !cat_hidden.hide_system_cursor);

    let unsupported =
        PointerEffects::from_inputs(CursorMode::Replace, true, DotMode::Always, false);
    assert!(unsupported.mode_active && !unsupported.hide_system_cursor);
}

#[test]
fn pointer_mode_respects_user_dot_mode_and_shows_always_dot_immediately_at_cursor() {
    let mut off = CatWorld::new(PhysicsParams::default());
    off.dot_mode = DotMode::Off;
    cursor(&mut off, 420., 260.);
    tick(&mut off, 30);
    off.set_pointer_mode(true);
    let s = tick(&mut off, 30);
    assert!(!s.show_dot && s.dot_alpha == 0.);
    assert_eq!(s.dot_mode, DotMode::Off);

    off.dot_mode = DotMode::Always;
    tick(&mut off, 30);
    let s = off.snapshot();
    assert!(s.show_dot && s.dot_alpha > 0.99);

    for saved in [DotMode::Smart, DotMode::Always] {
        let mut w = CatWorld::new(PhysicsParams::default());
        w.dot_mode = saved;
        cursor(&mut w, 420., 260.);
        tick(&mut w, 30);
        w.set_pointer_mode(true);

        for (x, y) in [(420., 260.), (650., 310.), (120., 640.)] {
            cursor(&mut w, x, y);
            let s = tick(&mut w, 20);
            assert_eq!(s.dot_mode, saved);
            assert_eq!(s.cursor_pos, (x, y));
            if saved == DotMode::Always {
                assert!(s.show_dot && s.dot_alpha > 0.95);
            }
        }

        w.dot_mode = DotMode::Off;
        let s = tick(&mut w, 60);
        assert!(
            !s.show_dot && s.dot_alpha == 0.,
            "pointer mode must not force dot on"
        );
        w.set_pointer_mode(false);
        assert_eq!(w.dot_mode, DotMode::Off);
    }
}

#[test]
fn pointer_mode_hugs_pointer_disables_retreat_and_sleeps_then_wakes_like_normal_follow() {
    let mut w = CatWorld::new(PhysicsParams {
        sit_after_secs: 0.8,
        idle_sleep_secs: 1.8,
        ..PhysicsParams::default()
    });
    w.set_follow(FollowSettings {
        keep_distance: 120.,
        give_way_scale: 1.5,
        track_path: true,
        ..FollowSettings::default()
    });
    cursor(&mut w, 200., 200.);
    tick(&mut w, 180);

    w.set_pointer_mode(true);
    for (x, y) in [(950., 200.), (950., 700.), (400., 700.), (400., 400.)] {
        cursor(&mut w, x, y);
        let s = tick(&mut w, 24); // 0.4s stops stay awake and hug tightly
        assert!(
            dist(s.cat_pos, s.cursor_pos) < 110.,
            "cat too far from pointer after short stop: {s:?}"
        );
        assert_eq!(s.retreat_progress, None);
        assert!(matches!(
            s.action,
            CatAction::Idle | CatAction::Walk | CatAction::Run
        ));
    }

    let mut saw_sit = false;
    let mut saw_lie = false;
    let mut saw_sleep = false;
    for _ in 0..600 {
        let a = tick(&mut w, 1).action;
        saw_sit |= a == CatAction::Sit;
        saw_lie |= a == CatAction::LieDown;
        if a == CatAction::Sleep {
            saw_sleep = true;
            break;
        }
    }
    assert!(
        saw_sit && saw_lie && saw_sleep,
        "expected sit -> lieDown -> sleep"
    );
    let s = w.snapshot();
    assert_eq!(s.retreat_progress, None);
    let asleep_pos = s.cat_pos;

    let s = tick(&mut w, 90);
    assert_eq!(s.action, CatAction::Sleep);
    assert!(
        dist(s.cat_pos, asleep_pos) < 2.,
        "sleeping cat must stay planted: {s:?}"
    );

    cursor(&mut w, asleep_pos.0 + 30., asleep_pos.1);
    assert_eq!(
        w.snapshot().action,
        CatAction::WakeUp,
        "pointer move wakes from sleep"
    );
    for (x, y) in [
        (asleep_pos.0 + 200., asleep_pos.1 + 80.),
        (600., 500.),
        (300., 300.),
    ] {
        cursor(&mut w, x, y);
    }
    let mut awake = false;
    for _ in 0..180 {
        let s = tick(&mut w, 1);
        if matches!(s.action, CatAction::Idle | CatAction::Walk | CatAction::Run) {
            awake = true;
            let s = tick(&mut w, 60);
            assert!(dist(s.cat_pos, s.cursor_pos) < 110., "{s:?}");
            assert_eq!(s.retreat_progress, None);
            break;
        }
    }
    assert!(awake, "cat never returned to active follow after wake");
}

#[test]
fn pointer_mode_rest_wakes_on_pointer_movement_with_follow_thresholds() {
    let mut w = CatWorld::new(PhysicsParams {
        sit_after_secs: 0.5,
        idle_sleep_secs: 1.2,
        ..PhysicsParams::default()
    });
    w.set_pointer_mode(true);
    cursor(&mut w, 500., 500.);
    tick(&mut w, 45);
    assert_eq!(w.snapshot().action, CatAction::Sit);

    cursor(&mut w, 504., 500.);
    assert_eq!(
        w.snapshot().action,
        CatAction::Idle,
        "sit wakes on small pointer drift like normal follow"
    );

    tick(&mut w, 180);
    assert_eq!(w.snapshot().action, CatAction::Sleep);
    let cur = w.snapshot().cursor_pos;
    cursor(&mut w, cur.0 + 2., cur.1);
    assert_eq!(
        w.snapshot().action,
        CatAction::Sleep,
        "2px jitter below sleep threshold must not wake"
    );
    cursor(&mut w, cur.0 + 8., cur.1);
    assert_eq!(
        w.snapshot().action,
        CatAction::WakeUp,
        "8px drift above 5px sleep threshold wakes like normal follow"
    );
}

#[test]
fn pointer_mode_keeps_click_strike_and_screen_switch_and_user_follow() {
    let mut w = CatWorld::new(PhysicsParams::default());
    let custom = FollowSettings {
        speed: 240.,
        track_path: false,
        fatigue: 0.5,
        keep_distance: 80.,
        give_way_scale: 1.2,
    };
    w.set_follow(custom);
    w.dot_mode = DotMode::Always;
    cursor(&mut w, 300., 300.);
    w.set_pointer_mode(true);

    w.push_input(GlobalInput::MouseDown(MouseButton::Left));
    let struck = (0..10).any(|_| tick(&mut w, 1).action.is_striking());
    assert!(struck, "click strike should still fire in pointer mode");

    w.switch_screen(1920., 1080., 500., 500.);
    let s = w.snapshot();
    assert!(s.show_dot && s.dot_alpha > 0.95);
    cursor(&mut w, 900., 800.);
    let s = tick(&mut w, 60);
    assert!(dist(s.cat_pos, s.cursor_pos) < 110., "{s:?}");

    w.set_follow(FollowSettings {
        speed: 180.,
        ..custom
    });
    assert_eq!(w.snapshot().dot_mode, DotMode::Always);
    w.dot_mode = DotMode::Off;
    w.set_pointer_mode(false);
    cursor(&mut w, 900., 800.);
    let s = tick(&mut w, 180);
    assert!(
        s.dot_mode == DotMode::Off && !s.show_dot && dist(s.cat_pos, s.cursor_pos) > 120.,
        "leaving pointer mode should keep user dot_mode and restore keep_distance: {s:?}"
    );
}

fn wrap_angle(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

#[test]
fn pointer_mode_turns_clockwise_or_ccw_to_fixed_angle_after_stillness_then_stops() {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    let left = FRAC_PI_2 + 7. * PI / 20.;
    let front = 3. * FRAC_PI_4;

    let run_case = |dx: f32, dy: f32, expected: f32, cw: bool| {
        let mut w = CatWorld::new(PhysicsParams::default());
        w.dot_mode = DotMode::Always;
        w.set_pointer_mode(true);
        w.switch_screen(1600., 1200., 800., 600.);
        cursor(&mut w, 800., 600.);
        tick(&mut w, 90);
        let (cx, cy) = w.snapshot().cat_pos;

        // Last cursor move resets idle time; sample yaw before the 0.5 s threshold.
        cursor(&mut w, cx + dx, cy + dy);
        tick(&mut w, 12);
        let yaw_at_02s = w.snapshot().yaw;
        tick(&mut w, 12);
        let start_yaw = w.snapshot().yaw;
        assert!(
            wrap_angle(start_yaw - yaw_at_02s).abs() < 0.2,
            "cat must still be holding its follow heading before faceAfter (0.5 s)"
        );

        let mut prev = start_yaw;
        let mut unwrapped = start_yaw;
        for _ in 0..180 {
            let s = tick(&mut w, 1);
            unwrapped += wrap_angle(s.yaw - prev);
            prev = s.yaw;
        }
        let s = w.snapshot();
        assert!(
            wrap_angle(expected - s.yaw).abs() < 0.08,
            "expected yaw near fixed target {expected}, got {s:?}"
        );
        let rotated = unwrapped - start_yaw;
        if cw {
            assert!(rotated > 1.5, "expected clockwise rotation, got {rotated}");
        } else {
            assert!(
                rotated < -1.5,
                "expected counterclockwise rotation, got {rotated}"
            );
        }

        let settled_yaw = s.yaw;
        let s = tick(&mut w, 180);
        assert!(
            wrap_angle(s.yaw - settled_yaw).abs() < 0.02,
            "cat must stay at the fixed angle once reached, drift={}",
            wrap_angle(s.yaw - settled_yaw)
        );
        assert!(dist(s.cat_pos, s.cursor_pos) < 110., "{s:?}");
        assert!(s.show_dot && s.dot_mode == DotMode::Always);
    };

    // Cursor to the right of cat -> clockwise turn to the front-left fixed angle.
    run_case(150., 0., front, true);
    // Cursor above cat -> counterclockwise turn to the left fixed angle.
    run_case(0., -130., left, false);
}

#[test]
fn pointer_mode_already_facing_preferred_window_keeps_heading() {
    use std::f32::consts::FRAC_PI_2;
    let mut w = CatWorld::new(PhysicsParams::default());
    w.set_pointer_mode(true);
    w.switch_screen(1600., 1200., 800., 600.);
    cursor(&mut w, 800., 600.);
    tick(&mut w, 60);
    let (cx, cy) = w.snapshot().cat_pos;

    // Direction down-left at yaw ~ 2.4 rad: inside [pi/2+0.5, pi/2+1.35].
    cursor(&mut w, cx - 120., cy + 120. * ELEV_SIN * 0.8);
    tick(&mut w, 30);
    let y0 = w.snapshot().yaw;
    if (0.5..1.35).contains(&(y0 - FRAC_PI_2)) {
        tick(&mut w, 180);
        assert!(
            (w.snapshot().yaw - y0).abs() < 0.12,
            "heading already inside preferred window should be kept: {y0} -> {}",
            w.snapshot().yaw
        );
    }
}

#[test]
fn pointer_mode_pointer_movement_prevents_and_cancels_fixed_angle_turn() {
    let mut w = CatWorld::new(PhysicsParams::default());
    w.set_pointer_mode(true);
    w.switch_screen(1600., 1200., 800., 600.);
    cursor(&mut w, 800., 600.);
    tick(&mut w, 90);

    // Keep moving back and forth slowly: idle timer keeps resetting so no face turn starts.
    for i in 0..180 {
        let x = 800.
            + if (i / 12) % 2 == 0 {
                8. * (i % 12) as f32
            } else {
                96. - 8. * (i % 12) as f32
            };
        cursor(&mut w, x, 600.);
        tick(&mut w, 1);
    }
    let yaw_moving = w.snapshot().yaw;
    tick(&mut w, 20); // 0.33 s still, still below faceAfter
    assert!(
        (w.snapshot().yaw - yaw_moving).abs() < 0.9,
        "should not run the 0.5s face turn before threshold"
    );

    // Now hold still until the face turn begins, then move the pointer to cancel it.
    cursor(&mut w, 900., 600.);
    tick(&mut w, 30);
    // Drive straight to the right after the turn has started.
    let yaw_before_move = w.snapshot().yaw;
    cursor(&mut w, 1250., 600.);
    let s = tick(&mut w, 60);
    assert!(
        dist(s.cat_pos, s.cursor_pos) < 110.,
        "after cancelling the turn cat must resume tight follow: {s:?}"
    );
    assert!(
        (s.cat_pos.0 - 1250.).abs() < 100.,
        "cat should move right toward new cursor rather than finishing the old face turn: {s:?}, prev yaw {yaw_before_move}"
    );
    assert_eq!(s.retreat_progress, None);
}

#[test]
fn pointer_mode_turn_speed_scales_fixed_angle_turn_rate() {
    let front = 3. * std::f32::consts::FRAC_PI_4;
    let ticks_to_target = |speed: f32| {
        let mut w = CatWorld::new(PhysicsParams {
            turn_speed: speed,
            ..PhysicsParams::default()
        });
        w.dot_mode = DotMode::Always;
        w.set_pointer_mode(true);
        w.switch_screen(1600., 1200., 800., 600.);
        cursor(&mut w, 800., 600.);
        tick(&mut w, 90);
        let (cx, cy) = w.snapshot().cat_pos;
        cursor(&mut w, cx + 150., cy);
        tick(&mut w, 30); // cross 0.5s stillness threshold, turn just starts
        for i in 1..=300 {
            let s = tick(&mut w, 1);
            if wrap_angle(front - s.yaw).abs() < 0.05 {
                return (i, w);
            }
        }
        panic!(
            "speed {speed}: turn never reached target: {:?}",
            w.snapshot()
        );
    };

    let (base_ticks, base_world) = ticks_to_target(1.0);
    let (fast_ticks, mut fast_world) = ticks_to_target(3.0);
    assert!(
        fast_ticks * 2 < base_ticks,
        "3x turn speed should reach target in well under half the time: 1x={base_ticks}, 3x={fast_ticks}"
    );
    fast_world.params.turn_speed = 1.0;
    fast_world.set_pointer_mode(false);
    fast_world.set_pointer_mode(true);
    assert_eq!(fast_world.params.turn_speed, 1.0);
    let s = tick(&mut fast_world, 120);
    assert!(wrap_angle(front - s.yaw).abs() < 0.08);
    assert!(wrap_angle(front - base_world.snapshot().yaw).abs() < 0.08);
}

#[test]
fn pointer_mode_enabled_while_pursuing_still_rests_and_sleeps() {
    for dot_mode in [DotMode::Off, DotMode::Smart, DotMode::Always] {
        let mut w = CatWorld::new(PhysicsParams::default());
        w.dot_mode = dot_mode;
        cursor(&mut w, 400., 300.);
        tick(&mut w, 120);

        // Move cursor to tray area, then click the mode item while pursuit speed > 0.
        for i in 0..24 {
            cursor(&mut w, 400. + i as f32 * 18., 300. - i as f32 * 9.);
            tick(&mut w, 1);
        }
        w.set_pointer_mode(true);
        for i in 0..24 {
            cursor(&mut w, 832. + i as f32 * 6., 84. + (i % 3) as f32 * 2.);
            tick(&mut w, 1);
        }
        w.set_pointer_mode(false);
        for i in 0..24 {
            cursor(&mut w, 850. - i as f32 * 12., 90. + i as f32 * 8.);
            tick(&mut w, 1);
        }
        w.set_pointer_mode(true);

        let mut saw_sit = false;
        let mut saw_lie = false;
        let mut saw_sleep = false;
        for frame in 0..600 {
            // Changing dot settings mid-session must not disturb sleep progression.
            if frame == 20 {
                w.dot_mode = match dot_mode {
                    DotMode::Off => DotMode::Always,
                    _ => DotMode::Off,
                };
            }
            let s = tick(&mut w, 1);
            saw_sit |= s.action == CatAction::Sit;
            saw_lie |= s.action == CatAction::LieDown;
            if s.action == CatAction::Sleep {
                saw_sleep = true;
                break;
            }
        }
        let s = w.snapshot();
        assert!(
            saw_sleep,
            "dot_mode={dot_mode:?}: expected sleep within 10s of toggling pointer mode back on, got {:?} at {:?} idle_pos {:?}",
            s.action, s.cat_pos, s.cursor_pos
        );
        assert!(
            saw_sit && saw_lie,
            "dot_mode={dot_mode:?}: saw_sit={saw_sit} saw_lie={saw_lie}"
        );
    }
}
