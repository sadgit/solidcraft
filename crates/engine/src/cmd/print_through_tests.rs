//! Tests for `inspect.print_through`: synthetic coupons built with real commands, each expected
//! finding derived by hand from the coupon's sizes and a 0.4 mm line (w).

use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

fn close(x: &Value, want: f64, tol: f64) -> bool {
    x.as_f64().is_some_and(|x| (x - want).abs() <= tol)
}

fn boxed(s: &mut Session, size: [f64; 3], corner: [f64; 3], operation: &str, name: &str) {
    run(s, "solid.box", json!({"length": size[0], "width": size[1], "height": size[2], "corner": corner, "operation": operation, "body_name": name}));
}

/// The findings of `kind`.
fn of<'a>(r: &'a Value, kind: &str) -> Vec<&'a Value> {
    r["findings"].as_array().map(|a| a.iter().filter(|f| f["kind"] == kind).collect()).unwrap_or_default()
}

/// A tube 40 mm across with a 0.8 mm skin (two lines), 4 mm tall, and a rib `t` thick fused to its
/// inside. A 0.4 rib (one line, under 1.7) opens its outer wall in every one of the 20 layers; 0.8
/// and 1.6 (two and four beads) leave nothing, nor does the skin.
#[test]
fn a_rib_on_a_curved_skin_opens_its_wall_only_when_under_two_lines() {
    for (t, narrow) in [(0.4, true), (0.8, false), (1.6, false)] {
        let mut s = Session::default();
        run(&mut s, "solid.cylinder", json!({"diameter": 40, "height": 4, "base": [0, 0, 0], "body_name": "Skin"}));
        run(&mut s, "solid.cylinder", json!({"diameter": 38.4, "height": 6, "base": [0, 0, -1], "operation": "cut"}));
        boxed(&mut s, [t, 6.0, 4.0], [-t / 2.0, 13.5, 0.0], "join", "Skin");
        let r = run(&mut s, "inspect.print_through", json!({}));
        assert_eq!(r["layers_checked"], 20, "{t}");
        assert!(of(&r, "dropped_wall").is_empty(), "{t}: {r}");
        assert!(of(&r, "open_centre_bead").is_empty(), "{t}: {r}");
        let walls = of(&r, "narrow_wall");
        if narrow {
            assert_eq!(walls.len(), 1, "{t}: {r}");
            let f = walls[0];
            assert!(close(&f["numbers"]["width_mm"], 0.4, 1e-6), "{f}");
            assert_eq!(f["layers"], json!([0, 19]));
            assert_eq!(f["severity"], "error");
            assert_eq!(f["fix"]["action"], "thicken");
            assert!(close(&f["fix"]["target_mm"], 0.8, 1e-12));
            assert!(close(&f["location"][0], 0.0, 1e-6), "{f}");
        } else {
            assert!(walls.is_empty(), "{t}: {r}");
        }
    }
}

/// A 0.8 mm rib stood off a flat 0.8 mm skin by `gap`: 0.05 (under the 0.1 fuse gap) fuses,
/// 0.2 (under one line) is ambiguous, 0.8 (two lines) is clear. One finding per gap, not one
/// from each side.
#[test]
fn a_stood_off_rib_fuses_is_ambiguous_or_is_clear_by_its_gap() {
    for (gap, kind) in [(0.05, Some("fused_gap")), (0.2, Some("ambiguous_gap")), (0.8, None)] {
        let mut s = Session::default();
        boxed(&mut s, [20.0, 0.8, 4.0], [0.0, 0.0, 0.0], "new", "Skin");
        boxed(&mut s, [0.8, 5.0, 4.0], [9.6, 0.8 + gap, 0.0], "new", "Rib");
        let r = run(&mut s, "inspect.print_through", json!({"bodies": ["Skin", "Rib"]}));
        let gaps: Vec<&Value> = of(&r, "fused_gap").into_iter().chain(of(&r, "ambiguous_gap")).collect();
        match kind {
            Some(k) => {
                assert_eq!(gaps.len(), 1, "{gap}: {r}");
                assert_eq!(gaps[0]["kind"], k);
                assert!(close(&gaps[0]["numbers"]["gap_mm"], gap, 1e-6), "{}", gaps[0]);
                assert_eq!(gaps[0]["layers"], json!([0, 19]));
                assert!(close(&gaps[0]["location"][1], 0.8 + gap / 2.0, 1e-6), "{}", gaps[0]);
            }
            None => assert!(gaps.is_empty(), "{gap}: {r}"),
        }
        assert!(of(&r, "narrow_wall").is_empty() && of(&r, "dropped_wall").is_empty(), "{gap}: {r}");
    }
}

/// A 6 × 1.2 × 4 pad on a flat 0.8 mm skin standing along the print direction, its foot at z = 8.
/// Abrupt, its first layer (40, z 8.1) reaches 1.2 mm past the layer below, atan(1.2 / 0.2) = 80.5°
/// from the skin, the layer's area going from 16 to 23.2 mm² (+45 %): fade over 5 × 1.2 = 6 mm.
/// Tapered 30° from the skin (a chamfer 1.15 deep and 1.15 / tan 30° = 1.992 tall, leaving a land
/// 0.05 deep), each layer reaches 0.2 × tan 30° = 0.115 mm past the one below, under 0.2: no start.
#[test]
fn an_abrupt_pad_is_flagged_and_a_thirty_degree_taper_is_not() {
    for tapered in [false, true] {
        let mut s = Session::default();
        boxed(&mut s, [20.0, 0.8, 20.0], [0.0, 0.0, 0.0], "new", "Skin");
        boxed(&mut s, [6.0, 1.2, 4.0], [7.0, 0.8, 8.0], "join", "Skin");
        if tapered {
            run(&mut s, "solid.chamfer", json!({"edges": [[10, 2.0, 8]], "distance": 1.992, "distance2": 1.15}));
        }
        let r = run(&mut s, "inspect.print_through", json!({"body": "Skin"}));
        let starts = of(&r, "abrupt_start");
        if tapered {
            assert!(starts.is_empty(), "{r}");
        } else {
            assert_eq!(starts.len(), 1, "{r}");
            let f = starts[0];
            assert_eq!(f["layers"], json!([40, 40]));
            assert!(close(&f["numbers"]["reach_mm"], 1.2, 0.02), "{f}");
            assert!(close(&f["numbers"]["start_angle_deg"], (1.2f64 / 0.2).atan().to_degrees(), 0.2), "{f}");
            assert!(close(&f["numbers"]["material_step"], 0.45, 1e-6), "{f}");
            assert!(close(&f["fix"]["fade_mm"], 6.0, 0.1), "{f}");
            assert_eq!(f["fix"]["taper_deg"], json!([30.0, 45.0]));
        }
    }
}

/// A 20 × 10 × 3 block with a slot 10 long cut to 0.4 mm of its edge: the 0.4 web (one line)
/// opens its outer wall, found once over its 10 mm (the outer face runs on a little past the slot's
/// corners, where the material is still under two lines), in every layer; nothing is dropped.
#[test]
fn a_slot_leaving_a_web_of_one_line_opens_the_web() {
    let mut s = Session::default();
    boxed(&mut s, [20.0, 10.0, 3.0], [0.0, 0.0, 0.0], "new", "Part");
    boxed(&mut s, [10.0, 10.6, 5.0], [5.0, 0.4, -1.0], "cut", "Part");
    let r = run(&mut s, "inspect.print_through", json!({}));
    let walls = of(&r, "narrow_wall");
    assert_eq!(walls.len(), 1, "{r}");
    let f = walls[0];
    assert!(close(&f["numbers"]["width_mm"], 0.4, 1e-6) && close(&f["numbers"]["length_mm"], 10.0, 0.5), "{f}");
    assert_eq!(f["layers"], json!([0, 14]));
    assert!(close(&f["location"][1], 0.2, 1e-6), "{f}");
    assert!(of(&r, "dropped_wall").is_empty(), "{r}");
}

/// Skins with 0.4 mm lines (w): 1.2 mm is three beads, the odd count leaving an open centre bead,
/// fixed at four (1.6 mm); 1.0 mm (2.5 w) and 0.8 mm are two beads that close; 0.64 mm (1.6 w) is
/// under 1.7 w, too thin for two.
#[test]
fn a_skin_of_an_odd_bead_count_leaves_an_open_centre_bead() {
    for (t, open, thin) in [(1.2, true, false), (1.0, false, false), (0.8, false, false), (0.64, false, true)] {
        let mut s = Session::default();
        boxed(&mut s, [20.0, t, 4.0], [0.0, 0.0, 0.0], "new", "Skin");
        let r = run(&mut s, "inspect.print_through", json!({}));
        let beads = of(&r, "open_centre_bead");
        assert_eq!(beads.len(), usize::from(open), "{t}: {r}");
        if open {
            let f = beads[0];
            assert_eq!(f["numbers"]["beads"], 3, "{f}");
            assert!(close(&f["numbers"]["wall_pairs"], 1.5, 1e-6) && close(&f["fix"]["target_mm"], 1.6, 1e-9), "{f}");
        }
        assert_eq!(of(&r, "narrow_wall").len(), usize::from(thin), "{t}: {r}");
        assert_eq!(r["summary"]["errors"], usize::from(thin), "{t}: {r}");
    }
}

#[test]
fn settings_out_of_range_and_missing_bodies_are_refused() {
    let mut s = Session::default();
    assert!(s.execute("inspect.print_through", &json!({})).is_err(), "nothing to check");
    boxed(&mut s, [2.0, 2.0, 2.0], [0.0, 0.0, 0.0], "new", "Part");
    for p in [
        json!({"line_width_mm": 0}),
        json!({"layer_height_mm": 1e-6}),
        json!({"fuse_gap_mm": 0.5}),
        json!({"max_start_angle_deg": 90}),
        json!({"min_taper_deg": 0}),
        json!({"print_direction": [0, 0, 0]}),
        json!({"bodies": ["Part", "Nope"]}),
    ] {
        assert!(s.execute("inspect.print_through", &p).is_err(), "{p}");
    }
}
