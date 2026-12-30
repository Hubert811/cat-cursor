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
fn pointer_mode_steps_aside_so_cursor_never_rest_on_cat() {
    const W: usize = 1200;
    const H: usize = 1000;
    let mut pixels = vec![0; W * H * 4];
    let mut render = SoftwareRenderer::new(SkinSource::ProceduralVector);

    fn min_gap(pixels: &[u8], pose: &cat_core::RenderState, w: usize, h: usize) -> f32 {
        let (x, y) = pose.cursor_pos;
        let mut gap = f32::INFINITY;
        for row in (y as usize).saturating_sub(150)..(y as usize + 150).min(h) {
            for col in (x as usize).saturating_sub(150)..(x as usize + 150).min(w) {
                if pixels[(row * w + col) * 4 + 3] > 160 {
                    gap = gap.min((row as f32 + 0.5 - y).hypot(col as f32 + 0.5 - x));
                }
            }
        }
        gap
    }

    let mut render_pose = |pose: &cat_core::RenderState| {
        let mut clean = *pose;
        clean.ripples = [None; 4];
        clean.click_ripple = None;
        clean.show_dot = false;
        render.render(
            &mut pixels,
            (W as u32, H as u32),
            1.,
            &clean,
            &DotStyle::default(),
            1.,
        );
        min_gap(&pixels, &clean, W, H)
    };

    for scale in [0.6, 1.0, 1.6] {
        for deg in (0..360).step_by(30) {
            let mut w = CatWorld::new(Default::default());
            w.set_scale(scale);
            w.set_pointer_mode(true);
            w.switch_screen(W as f32, H as f32, 600., 500.);
            for _ in 0..60 {
                w.step(1. / 60.);
            }
            let (cx, cy) = w.snapshot().cat_pos;
            let rad = (deg as f32).to_radians();
            for step in 1..=30 {
                let r = 60. * (1. - step as f32 / 30.);
                w.push_input(GlobalInput::PointerMove {
                    x: cx + rad.cos() * r,
                    y: cy + rad.sin() * r,
                });
                w.step(1. / 60.);
            }
            w.push_input(GlobalInput::PointerMove { x: cx, y: cy });
            for settle in 1..=60 {
                w.step(1. / 60.);
                if settle == 30 || settle == 60 {
                    let pose = w.snapshot();
                    let gap = render_pose(&pose);
                    assert!(
                        gap >= 10.,
                        "scale {scale} deg {deg} settle {settle}: gap {gap:.1}"
                    );
                }
            }
        }

        let mut w = CatWorld::new(Default::default());
        w.set_scale(scale);
        w.set_pointer_mode(true);
        w.switch_screen(W as f32, H as f32, 600., 500.);
        for _ in 0..60 {
            w.step(1. / 60.);
        }
        for i in 0..240 {
            let a = i as f32 * 0.035;
            let (cx, cy) = w.snapshot().cat_pos;
            w.push_input(GlobalInput::PointerMove {
                x: cx + a.cos() * 30.,
                y: cy + a.sin() * 30.,
            });
            w.step(1. / 60.);
        }
        for _ in 0..45 {
            w.step(1. / 60.);
        }
        let pose = w.snapshot();
        let gap = render_pose(&pose);
        assert!(gap >= 10., "orbit scale {scale}: gap {gap:.1}");
    }

    for (ax, ay) in [
        (600., 500.),
        (40., 40.),
        (1160., 960.),
        (1160., 40.),
        (40., 960.),
    ] {
        for deg in [0f32, 90., 180., 270.] {
            let mut w = CatWorld::new(Default::default());
            w.set_pointer_mode(true);
            w.switch_screen(W as f32, H as f32, ax, ay);
            for _ in 0..60 {
                w.step(1. / 60.);
            }
            let rad = deg.to_radians();
            for i in 0..=90 {
                let t = i as f32 / 60.;
                w.push_input(GlobalInput::PointerMove {
                    x: ax - rad.cos() * 80. + rad.cos() * t * 100.,
                    y: ay - rad.sin() * 80. + rad.sin() * t * 100.,
                });
                w.step(1. / 60.);
                if i % 18 == 0 {
                    let pose = w.snapshot();
                    let gap = render_pose(&pose);
                    assert!(
                        gap >= 10.,
                        "drag from ({ax},{ay}) deg {deg} step {i}: gap {gap:.1}"
                    );
                }
            }
        }
    }
}
