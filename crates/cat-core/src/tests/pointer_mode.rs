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
fn pointer_mode_hugs_pointer_disables_retreat_and_never_sleeps() {
    let mut w = CatWorld::new(PhysicsParams::default());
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
        let s = tick(&mut w, 60);
        assert!(
            dist(s.cat_pos, s.cursor_pos) < 110.,
            "cat too far from pointer after stop: {s:?}"
        );
        assert_eq!(s.retreat_progress, None);
    }

    let s = tick(&mut w, 600);
    assert!(!matches!(
        s.action,
        CatAction::Sit | CatAction::LieDown | CatAction::Sleep
    ));
    assert!(dist(s.cat_pos, s.cursor_pos) < 110., "{s:?}");

    cursor(&mut w, s.cat_pos.0, s.cat_pos.1);
    let s = tick(&mut w, 180);
    assert_eq!(s.retreat_progress, None);
    assert!(dist(s.cat_pos, s.cursor_pos) < 110., "{s:?}");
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

#[test]
fn pointer_mode_rotates_counterclockwise_on_body_overlap_and_restores_tight_follow() {
    let mut w = CatWorld::new(PhysicsParams::default());
    w.dot_mode = DotMode::Always;
    w.set_pointer_mode(true);
    cursor(&mut w, 600., 500.);
    tick(&mut w, 120);
    let (cx, cy) = w.snapshot().cat_pos;

    cursor(&mut w, cx, cy - 50.);
    let start_yaw = w.snapshot().yaw;
    let mut prev_yaw = start_yaw;
    let mut unwrapped = start_yaw;
    for _ in 0..120 {
        let s = tick(&mut w, 1);
        unwrapped += (s.yaw - prev_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        prev_yaw = s.yaw;
        assert_ne!(s.action, CatAction::Sleep);
    }
    assert!(
        (unwrapped - start_yaw) < -2.0,
        "expected counterclockwise yaw rotation while dot overlaps cat body, got {:.1} deg",
        (unwrapped - start_yaw).to_degrees()
    );

    let yaw_a = w.snapshot().yaw;
    tick(&mut w, 180);
    let yaw_b = w.snapshot().yaw;
    let drift = (yaw_b - yaw_a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    assert!(
        drift.abs() < 0.2,
        "cat should settle after avoiding dot, drift={drift}"
    );
    assert_eq!(w.snapshot().dot_mode, DotMode::Always);
    assert!(w.snapshot().show_dot);

    cursor(&mut w, 1150., 820.);
    let s = tick(&mut w, 90);
    assert!(
        dist(s.cat_pos, s.cursor_pos) < 110.,
        "after dot leaves body, cat must resume original tight follow: {s:?}"
    );
    assert_eq!(s.retreat_progress, None);
}
