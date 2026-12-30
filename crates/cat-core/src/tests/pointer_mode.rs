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
fn pointer_effects_never_hide_cursor_without_cat_or_dot_or_platform_support() {
    let follow = PointerEffects::from_inputs(CursorMode::Follow, true, true);
    assert!(!follow.mode_active && !follow.hide_system_cursor && !follow.force_dot);

    let active = PointerEffects::from_inputs(CursorMode::Replace, true, true);
    assert!(
        active.mode_active && active.hide_system_cursor && active.force_dot && active.tight_follow
    );

    let cat_hidden = PointerEffects::from_inputs(CursorMode::Replace, false, true);
    assert!(!cat_hidden.hide_system_cursor);
    assert!(cat_hidden.force_dot);

    let unsupported = PointerEffects::from_inputs(CursorMode::Replace, true, false);
    assert!(!unsupported.hide_system_cursor);
    assert!(unsupported.force_dot);
}

#[test]
fn pointer_mode_shows_dot_at_cursor_immediately_and_preserves_user_dot_mode() {
    for saved in [DotMode::Off, DotMode::Smart, DotMode::Always] {
        let mut w = CatWorld::new(PhysicsParams::default());
        w.dot_mode = saved;
        cursor(&mut w, 420., 260.);
        tick(&mut w, 30);

        w.set_pointer_mode(true);
        let s = w.snapshot();
        assert!(s.show_dot && s.dot_alpha == 1.);
        assert_eq!(s.dot_mode, DotMode::Always);
        assert_eq!(s.cursor_pos, (420., 260.));

        for (x, y) in [(420., 260.), (650., 310.), (120., 640.), (120., 640.)] {
            cursor(&mut w, x, y);
            let s = tick(&mut w, 20);
            assert!(s.show_dot && s.dot_alpha == 1.);
            assert_eq!(s.cursor_pos, (x, y));
            assert_eq!(w.dot_mode, saved);
        }

        w.set_pointer_mode(false);
        assert_eq!(w.dot_mode, saved);
        assert_eq!(w.snapshot().dot_mode, saved);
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
    w.dot_mode = DotMode::Off;
    cursor(&mut w, 300., 300.);
    w.set_pointer_mode(true);

    w.push_input(GlobalInput::MouseDown(MouseButton::Left));
    let struck = (0..10).any(|_| tick(&mut w, 1).action.is_striking());
    assert!(struck, "click strike should still fire in pointer mode");

    w.switch_screen(1920., 1080., 500., 500.);
    let s = w.snapshot();
    assert!(s.show_dot && s.dot_alpha == 1.);
    cursor(&mut w, 900., 800.);
    let s = tick(&mut w, 60);
    assert!(dist(s.cat_pos, s.cursor_pos) < 110., "{s:?}");

    w.set_follow(FollowSettings {
        speed: 180.,
        ..custom
    });
    assert_eq!(w.snapshot().dot_mode, DotMode::Always);
    w.set_pointer_mode(false);
    cursor(&mut w, 900., 800.);
    let s = tick(&mut w, 180);
    assert!(
        s.dot_mode == DotMode::Off && !s.show_dot && dist(s.cat_pos, s.cursor_pos) > 120.,
        "leaving pointer mode should restore user dot_mode and keep_distance: {s:?}"
    );
}
