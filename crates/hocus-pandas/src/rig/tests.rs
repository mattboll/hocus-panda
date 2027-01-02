use std::time::Duration;

use super::*;
use crate::Secretary;

const FRAME: Duration = Duration::from_micros(16_667);

/// `svg` drawn at `scale`, its pixels.
fn pixels(svg: &str, scale: f32) -> Vec<u8> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("svg");
    let size = tree.size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    )
    .expect("pixmap");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.take()
}

/// A still drawing in a frame's box: the drawing's grown by the margin.
fn in_frame_box(still: &str) -> String {
    let (w, h) = (126.0 + 2.0 * MARGIN, 120.5 + 2.0 * MARGIN);
    still.replace(
        "viewBox=\"-3 -3.5 126 120.5\" width=\"126\" height=\"120.5\"",
        &format!(
            "viewBox=\"{} {} {w} {h}\" width=\"{w}\" height=\"{h}\"",
            -3.0 - MARGIN,
            -3.5 - MARGIN
        ),
    )
}

/// How long `actor` moves, stepped at 60 frames a second (at most 10 s).
fn moves_for(actor: &mut Actor) -> Duration {
    let mut t = Duration::ZERO;
    while actor.step(FRAME) && t < Duration::from_secs(10) {
        t += FRAME;
    }
    t
}

#[test]
fn each_mood_at_rest_is_its_still_drawing() {
    for mood in Mood::ALL {
        for dress in [Dress::Plain, Dress::Visor, Dress::Glasses] {
            let rig = Actor::still(mood).draw(dress);
            let still = in_frame_box(&dress.wear(mood.still(), mood));
            for scale in [1.0, 42.0 / 126.0 * 2.0, 3.0] {
                assert!(
                    pixels(&rig.svg, scale) == pixels(&still, scale),
                    "{} in {dress:?} at {scale}: the rig at rest is not its drawing",
                    mood.name()
                );
            }
            assert_eq!(rig.alpha, if mood == Mood::Resting { ASLEEP } else { 1.0 });
        }
        assert_eq!(
            Actor::still(mood).frame(Dress::Plain),
            None,
            "nothing drawn at rest"
        );
    }
}

#[test]
fn every_change_comes_back_to_its_still_drawing_then_draws_nothing() {
    let agents = [
        Mood::Working,
        Mood::Waiting,
        Mood::Stuck,
        Mood::Done,
        Mood::Resting,
    ];
    for from in agents {
        for to in agents {
            let mut actor = Actor::still(from);
            actor.change(to);
            assert!(actor.moves());
            let mid = actor.clone();
            let lasts = moves_for(&mut actor);
            assert!(
                lasts < Duration::from_secs(6),
                "{} to {}: {lasts:?}",
                from.name(),
                to.name()
            );
            assert!(!actor.moves() && actor.mood() == to);
            assert_eq!(actor.frame(Dress::Plain), None);
            assert!(!actor.step(FRAME), "nothing more once still");
            // Its last frame is the still drawing, to the pixel.
            let mut before = mid;
            let mut last = None;
            while before.moves() {
                last = before.frame(Dress::Plain);
                before.step(FRAME);
            }
            let last = last.expect("frames");
            let still = in_frame_box(to.still());
            let (a, b) = (pixels(&last.svg, 1.0), pixels(&still, 1.0));
            let off = a
                .iter()
                .zip(&b)
                .filter(|(x, y)| x.abs_diff(**y) > 24)
                .count();
            assert!(
                off < 40,
                "{} to {}: {off} channels off",
                from.name(),
                to.name()
            );
        }
    }
}

#[test]
fn each_change_moves_as_long_as_measured_on_the_mockup() {
    // Until the drawing is still again (the spec's "Measured").
    let lasts = |from: Mood, to: Mood| {
        let mut actor = Actor::still(from);
        actor.change(to);
        moves_for(&mut actor).as_secs_f32()
    };
    let near = |s: f32, want: f32| (s - want).abs() < 0.5;
    let to_waiting = lasts(Mood::Working, Mood::Waiting);
    let to_stuck = lasts(Mood::Working, Mood::Stuck);
    let to_done = lasts(Mood::Working, Mood::Done);
    let to_working = lasts(Mood::Waiting, Mood::Working);
    let to_resting = lasts(Mood::Done, Mood::Resting);
    assert!(near(to_waiting, 3.2), "to waiting {to_waiting}");
    assert!(near(to_stuck, 3.2), "to stuck {to_stuck}");
    assert!(near(to_done, 3.6), "to done {to_done}");
    assert!(near(to_working, 3.7), "to working {to_working}");
    assert!(near(to_resting, 5.2), "to resting {to_resting}");
    let mut pointer = Actor::still(Mood::Working);
    pointer.replay();
    let pointer = moves_for(&mut pointer).as_secs_f32();
    assert!(near(pointer, 3.0), "the pointer {pointer}");
}

#[test]
fn a_change_moves_the_drawing_and_every_frame_is_a_drawing() {
    for to in [Mood::Waiting, Mood::Stuck, Mood::Done, Mood::Resting] {
        let mut actor = Actor::still(Mood::Working);
        actor.change(to);
        let mut t = Duration::ZERO;
        let mut moved = false;
        while let Some(frame) = actor.frame(Dress::Plain) {
            let tree = resvg::usvg::Tree::from_str(&frame.svg, &resvg::usvg::Options::default());
            assert!(tree.is_ok(), "{} at {t:?}", to.name());
            if t == Duration::from_millis(400) {
                let (a, b) = (
                    pixels(&frame.svg, 1.0),
                    pixels(&in_frame_box(to.still()), 1.0),
                );
                moved = a != b;
            }
            actor.step(Duration::from_millis(50));
            t += Duration::from_millis(50);
        }
        assert!(moved, "{} is not its still drawing mid-change", to.name());
    }
}

#[test]
fn the_motion_is_the_same_at_60_or_30_frames_a_second() {
    let mut sixty = Actor::still(Mood::Working);
    let mut thirty = Actor::still(Mood::Working);
    sixty.change(Mood::Done);
    thirty.change(Mood::Done);
    for _ in 0..60 {
        sixty.step(Duration::from_secs(1) / 60);
    }
    for _ in 0..30 {
        thirty.step(Duration::from_secs(1) / 30);
    }
    let near = |a: f32, b: f32| (a - b).abs() < 1e-2;
    assert!(near(sixty.y, thirty.y) && near(sixty.body.squash.x, thirty.body.squash.x));
    assert!((0..3).all(|i| near(sixty.hat[i].x, thirty.hat[i].x)));
    assert!(near(sixty.arms[0].0.x, thirty.arms[0].0.x));
}

#[test]
fn a_resting_panda_dims_as_it_falls_asleep() {
    let mut actor = Actor::still(Mood::Working);
    actor.change(Mood::Resting);
    let alpha = |a: &Actor| a.frame(Dress::Plain).map(|f| f.alpha);
    assert_eq!(alpha(&actor), Some(1.0));
    for _ in 0..60 {
        actor.step(FRAME);
    }
    assert!(alpha(&actor).is_some_and(|a| a > ASLEEP && a < 1.0));
    for _ in 0..60 {
        actor.step(FRAME);
    }
    assert!(alpha(&actor).is_some_and(|a| (a - ASLEEP).abs() < 1e-3));
}

#[test]
fn an_arrival_drops_in_bounces_looks_round_and_rests() {
    let mut actor = Actor::still(Mood::Working);
    // From 70 px above a 42 px panda.
    actor.arrive(70.0 * 3.0);
    let first = actor.frame(Dress::Plain).expect("a frame");
    assert!((first.lift + 210.0).abs() < 1e-3, "{}", first.lift);
    let lasts = moves_for(&mut actor).as_secs_f32();
    assert!((lasts - 4.2).abs() < 0.6, "an arrival {lasts}");
    assert_eq!(actor.frame(Dress::Plain), None);
}

#[test]
fn a_look_turns_the_eyes_first_then_the_head() {
    let mut actor = Actor::still(Mood::Waiting);
    actor.look(0.0, 1.0, 0.0, 0.75);
    for _ in 0..6 {
        actor.step(FRAME);
    }
    let b = actor.body;
    assert!(b.eyes_y.x > b.head_y.x && b.head_y.x > 0.0, "{b:?}");
    let lasts = moves_for(&mut actor);
    assert!(lasts < Duration::from_secs(3), "{lasts:?}");
}

#[test]
fn a_slide_swings_the_ears_then_they_settle() {
    let mut actor = Actor::still(Mood::Working);
    // A small push does not wake it.
    actor.push(20.0);
    assert!(!actor.moves());
    // A row starting to slide, for a sixth of a second.
    for _ in 0..10 {
        actor.push(4000.0);
        actor.step(FRAME);
    }
    assert!(actor.body.ear_l.x.abs() > 0.5, "{:?}", actor.body.ear_l);
    assert!(moves_for(&mut actor) < Duration::from_secs(4));
}

#[test]
fn a_leave_waves_bows_falls_out_and_is_gone() {
    let mut actor = Actor::still(Mood::Working);
    actor.leave();
    // It waves in the wink pose, still in its place.
    // A step is at most 0.1 s: stepped by frames.
    let at = |actor: &mut Actor, secs: f32| {
        for _ in 0..(secs / FRAME.as_secs_f32()).round() as u32 {
            actor.step(FRAME);
        }
        actor.frame(Dress::Plain)
    };
    let waving = at(&mut actor, 1.0).expect("it waves");
    assert_eq!(actor.mood(), Mood::Wink);
    assert!(waving.lift.abs() < 1.0 && waving.alpha > 0.99, "{waving:?}");
    // Out of its row by 2.3 s, faded: the row then folds.
    let falling = at(&mut actor, 1.3).expect("it falls");
    assert!(falling.lift > FALL_FADE * 0.8, "{}", falling.lift);
    assert!(falling.alpha < 0.2, "{}", falling.alpha);
    let lasts = 2.3 + moves_for(&mut actor).as_secs_f32();
    assert!((lasts - 2.4).abs() < 0.05, "a leave {lasts}");
    assert!(actor.gone());
    assert_eq!(actor.frame(Dress::Plain), None);
    // Gone, the wave lifts it no more.
    actor.lift(10.5);
    assert!(!actor.moves());
}

#[test]
fn the_wave_lifts_it_once_then_it_rests() {
    let mut actor = Actor::still(Mood::Working);
    // 3.5 px at a 42 px panda.
    actor.lift(3.5 * 3.0);
    let mut top: f32 = 0.0;
    for _ in 0..30 {
        actor.step(Duration::from_millis(10));
        if let Some(f) = actor.frame(Dress::Plain) {
            top = top.min(f.lift);
        }
    }
    assert!((top + 10.5).abs() < 0.6, "lifted {top}");
    let lasts = moves_for(&mut actor).as_secs_f32();
    assert!(lasts < 2.0, "a lift {lasts}");
    assert_eq!(actor.frame(Dress::Plain), None);
}

#[test]
fn a_greeting_waves_the_hat_in_place_once_then_rests() {
    let mut actor = Actor::still(Mood::Wink);
    actor.greet();
    let mut waved: f32 = 0.0;
    for _ in 0..90 {
        actor.step(FRAME);
        let f = actor.frame(Dress::Plain).expect("it moves");
        assert!(f.lift.abs() < 1e-3, "it hops: {}", f.lift);
        waved = waved.max(actor.wave.abs());
    }
    assert!(waved > 5.0, "the hat waved {waved}");
    let lasts = 1.5 + moves_for(&mut actor).as_secs_f32();
    assert!(lasts < 4.0, "a greeting {lasts}");
    assert_eq!(actor.frame(Dress::Plain), None);
}

/// The secretary's still drawing in a frame's box.
fn in_her_frame_box(still: &str) -> String {
    let side = 120.0 + 2.0 * MARGIN;
    still.replace(
        "viewBox=\"0 0 120 120\" width=\"120\" height=\"120\"",
        &format!(
            "viewBox=\"{m} {m} {side} {side}\" width=\"{side}\" height=\"{side}\"",
            m = -MARGIN
        ),
    )
}

#[test]
fn the_secretary_at_rest_is_her_still_drawing() {
    for s in [Secretary::Calm, Secretary::Waiting, Secretary::Stuck] {
        let rig = Actor::secretary(s).draw(Dress::Plain);
        let still = in_her_frame_box(s.still());
        for scale in [1.0, 30.0 / 120.0 * 2.0, 3.0] {
            assert!(
                pixels(&rig.svg, scale) == pixels(&still, scale),
                "{s:?} at {scale}: the rig at rest is not her drawing"
            );
        }
        assert_eq!(rig.alpha, 1.0);
    }
}

#[test]
fn her_ear_turns_in_300_ms_as_she_blinks_then_she_rests() {
    let mut her = Actor::secretary(Secretary::Calm);
    her.becomes(Secretary::Waiting);
    let fill = |a: &Actor| {
        let svg = a.frame(Dress::Plain).expect("she moves").svg;
        let at = svg.find("cx=\"85\" cy=\"33\"").expect("her ear");
        let fill = &svg[at..];
        let fill = &fill[fill.find("fill=\"").expect("its fill") + 6..];
        fill[..7].to_owned()
    };
    for _ in 0..12 {
        her.step(FRAME);
    }
    // Halfway, between her green and her amber.
    let mid = fill(&her);
    assert!(mid != "#7BC47F" && mid != "#F5B44A", "{mid}");
    assert!(her.base().blink > 0.0 || her.t > 0.1);
    for _ in 0..12 {
        her.step(FRAME);
    }
    assert_eq!(fill(&her), "#F5B44A");
    assert!(moves_for(&mut her) < Duration::from_secs(3));
    assert_eq!(her.frame(Dress::Plain), None);
    // Becoming what she is moves nothing.
    her.becomes(Secretary::Waiting);
    assert!(!her.moves());
}

#[test]
fn she_radiates_three_rings_and_hops_twice() {
    let mut her = Actor::secretary(Secretary::Waiting);
    her.radiate(7.7);
    let (mut hops, mut up, mut rings) = (0, false, 0);
    for _ in 0..150 {
        her.step(FRAME);
        let Some(f) = her.frame(Dress::Plain) else {
            break;
        };
        // Her hops, not their bounces (each lower than both).
        if f.lift < -5.0 && !up {
            hops += 1;
        }
        up = f.lift < -5.0;
        if f.svg.contains("id=\"ring1\"") && f.svg.contains("#F5B44A") {
            rings += 1;
        }
    }
    assert_eq!(hops, 2);
    assert!(rings > 100, "her rings drawn {rings} frames");
    assert!(moves_for(&mut her) < Duration::from_secs(2));
    assert!(!her.draw(Dress::Plain).svg.contains("id=\"ring1\""));
}

/// The peek's trip (#1038): the crouch squashes it and dips its neck, the
/// lean turns it from its hips, a landing squashes it with its ears
/// following through; each comes back to its still drawing.
#[test]
fn the_trips_crouch_lean_and_landing_come_back_to_rest() {
    let mut actor = Actor::still(Mood::Waiting);
    actor.crouch(0.14, 1.6);
    for _ in 0..6 {
        actor.step(FRAME);
    }
    assert!(actor.body.squash.x < -0.02, "{:?}", actor.body.squash);
    assert!(actor.body.neck.x > 0.2, "{:?}", actor.body.neck);
    assert!(moves_for(&mut actor) < Duration::from_secs(3));

    actor.lean(-13.0, 0.5, 0.12);
    for _ in 0..24 {
        actor.step(FRAME);
    }
    assert!(actor.body.lean.x < -6.0, "{:?}", actor.body.lean);
    let svg = actor.frame(Dress::Plain).expect("a frame").svg;
    assert!(svg.contains("rotate(-"), "the torso leans");
    assert!(moves_for(&mut actor) < Duration::from_secs(4));

    actor.land(120.0);
    actor.step(FRAME);
    actor.step(FRAME);
    assert!(actor.body.squash.x < 0.0, "{:?}", actor.body.squash);
    assert!(actor.body.ear_l.x.abs() > 0.1, "{:?}", actor.body.ear_l);
    assert!(moves_for(&mut actor) < Duration::from_secs(4));
    assert!(actor.frame(Dress::Plain).is_none());
    let still = Actor::still(Mood::Waiting).draw(Dress::Plain).svg;
    assert_eq!(actor.draw(Dress::Plain).svg, still);
}

/// A burst played in place neither hops nor leaves it in the air.
#[test]
fn a_burst_in_place_does_not_hop() {
    let mut actor = Actor::still(Mood::Done);
    actor.burst(0.02);
    for _ in 0..30 {
        actor.step(FRAME);
        assert!(!actor.airborne());
    }
    assert!(moves_for(&mut actor) < Duration::from_secs(6));
}
