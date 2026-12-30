//! Check visible body clearance on the final software-rendered frame.
use crate::{DotStyle, SkinSource, software::SoftwareRenderer};
use cat_core::{CatWorld, FollowSettings, GlobalInput, MouseButton};

#[test]
fn shaoye_leaves_room_while_approaching_a_click_and_after_a_short_backstep() {
    const W: usize = 1024;
    const H: usize = 860;
    let mut pixels = vec![0; W * H * 4];
    use MouseButton::*;
    for (dx, dy, scale, button) in [
        (0., -1., 1., Left),
        (1., 0., 1., Left),
        (-1., 0., 1., Left),
        (0., 1., 1., Left),
        (1., -1., 1., Left),
        (-1., -1., 1., Left),
        (1., 1., 1., Left),
        (-1., 1., 1., Left),
        (1., -1., 0.5, Right),
        (1., -1., 1.5, Right),
        (-1., 0., 1., Middle),
    ] {
        let mut render = SoftwareRenderer::new(SkinSource::ProceduralVector);
        let mut w = CatWorld::new(Default::default());
        w.set_scale(scale);
        w.set_follow(FollowSettings {
            keep_distance: 32.,
            give_way_scale: 0.25,
            ..Default::default()
        });
        w.switch_screen(W as f32, H as f32, 512., 430.);
        let mut retreated = false;
        let mut struck = false;
        for i in 1..=420 {
            let distance = i.min(180) as f32;
            w.push_input(GlobalInput::PointerMove {
                x: 512. + distance * dx,
                y: 430. + distance * dy,
            });
            if i == 150 {
                w.push_input(GlobalInput::MouseDown(button));
                w.push_input(GlobalInput::MouseUp(button));
            }
            w.step(1. / 60.);
            let mut pose = w.snapshot();
            retreated |= pose.retreat_progress.is_some_and(|p| p > 0.2);
            let contact = pose.click_ripple.is_some_and(|(_, t)| t == 0.);
            struck |= contact;
            if !contact && ![120, 155, 174, 190, 210, 250, 300].contains(&i) {
                continue;
            }
            // The click ripple belongs at the cursor and is intentionally exempt.
            pose.ripples = [None; 4];
            pose.click_ripple = None;
            pose.show_dot = false;
            render.render(
                &mut pixels,
                (W as u32, H as u32),
                1.,
                &pose,
                &DotStyle::default(),
                scale,
            );
            let (x, y) = pose.cursor_pos;
            let mut gap = f32::INFINITY;
            for row in (y as usize - 60)..(y as usize + 60) {
                for col in (x as usize - 60)..(x as usize + 60) {
                    if pixels[(row * W + col) * 4 + 3] > 160 {
                        gap = gap.min((row as f32 + 0.5 - y).hypot(col as f32 + 0.5 - x));
                    }
                }
            }
            assert!(
                gap >= 32.,
                "{dx},{dy} at {scale}x frame {i} {:?} gap {gap}, center {:?} cursor {:?}",
                pose.action,
                pose.cat_pos,
                pose.cursor_pos
            );
        }
        assert!(
            struck && retreated,
            "{dx},{dy} at {scale}x: {:?}",
            w.snapshot()
        );
    }
}

#[test]
fn pointer_mode_rotates_counterclockwise_when_dot_lands_on_cat() {
    const W: usize = 1200;
    const H: usize = 1000;
    let mut pixels = vec![0; W * H * 4];
    let mut render = SoftwareRenderer::new(SkinSource::ProceduralVector);

    let min_gap = |pixels: &[u8], pose: &cat_core::RenderState| {
        let (x, y) = pose.cursor_pos;
        let mut gap = f32::INFINITY;
        for row in (y as usize).saturating_sub(180)..((y as usize + 180).min(H)) {
            for col in (x as usize).saturating_sub(180)..((x as usize + 180).min(W)) {
                if pixels[(row * W + col) * 4 + 3] > 160 {
                    gap = gap.min((row as f32 + 0.5 - y).hypot(col as f32 + 0.5 - x));
                }
            }
        }
        gap
    };

    for scale in [0.6, 1.0, 1.6] {
        for deg in [225u32, 250, 270, 290, 315] {
            for r in [0., 35., 65.] {
                let mut w = CatWorld::new(Default::default());
                w.dot_mode = cat_core::DotMode::Always;
                w.set_scale(scale);
                w.set_pointer_mode(true);
                w.switch_screen(W as f32, H as f32, 600., 500.);
                for _ in 0..60 {
                    w.step(1. / 60.);
                }
                let (cx, cy) = w.snapshot().cat_pos;
                let rad = (deg as f32).to_radians();
                w.push_input(cat_core::GlobalInput::PointerMove {
                    x: cx + rad.cos() * r * scale,
                    y: cy + rad.sin() * r * scale,
                });
                let start_yaw = w.snapshot().yaw;
                let mut prev_yaw = start_yaw;
                let mut unwrapped = start_yaw;
                for _ in 0..300 {
                    w.step(1. / 60.);
                    let yaw = w.snapshot().yaw;
                    unwrapped += (yaw - prev_yaw + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI;
                    prev_yaw = yaw;
                }
                let ccw_deg = (unwrapped - start_yaw).to_degrees();
                assert!(
                    ccw_deg < -30.,
                    "dot on cat (scale {scale} deg {deg} r {r}) must turn cat counterclockwise, got {ccw_deg:.1} deg"
                );

                let yaw_before = w.snapshot().yaw;
                let mut clear_gaps = Vec::new();
                for f in 0..120 {
                    w.step(1. / 60.);
                    if f == 59 || f == 119 {
                        let mut pose = w.snapshot();
                        pose.show_dot = false;
                        pose.ripples = [None; 4];
                        pose.click_ripple = None;
                        render.render(
                            &mut pixels,
                            (W as u32, H as u32),
                            1.,
                            &pose,
                            &DotStyle::default(),
                            scale,
                        );
                        clear_gaps.push(min_gap(&pixels, &pose));
                    }
                }
                let yaw_after = w.snapshot().yaw;
                let yaw_drift = ((yaw_after - yaw_before + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI)
                    .to_degrees()
                    .abs();
                let min_clear = clear_gaps[0].min(clear_gaps[1]);
                assert!(
                    yaw_drift < 5. && min_clear >= 5.,
                    "avoidance must settle clear of fur: scale {scale} deg {deg} r {r} yaw_drift {yaw_drift:.1} gap {min_clear:.1}"
                );
            }
        }
    }
}
