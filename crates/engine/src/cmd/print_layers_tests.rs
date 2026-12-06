//! Tests for `inspect.layers`: bodies built with real commands, each layer's measures derived by
//! hand from the body's shape.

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

fn block(s: &mut Session, size: [f64; 3], corner: [f64; 3], operation: &str) {
    run(
        s,
        "solid.box",
        json!({"length": size[0], "width": size[1], "height": size[2], "corner": corner, "operation": operation, "body_name": "Part"}),
    );
}

/// A 20 × 10 × 5 block in 0.2 mm layers: 25 layers, each the 200 mm² footprint with a 60 mm
/// perimeter, one island; its relative time 2 × 60 + 200 × 0.15 / 0.4 = 195 mm of path; no jumps;
/// one island, on the bed.
#[test]
fn a_block_has_its_footprint_in_every_layer_and_no_jumps() {
    let mut s = Session::default();
    block(&mut s, [20.0, 10.0, 5.0], [0.0, 0.0, 0.0], "new");
    let r = run(&mut s, "inspect.layers", json!({}));
    let b = &r["bodies"][0];
    let layers = b["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 25);
    for (i, l) in layers.iter().enumerate() {
        assert!(close(&l["level_mm"], 0.1 + 0.2 * i as f64, 1e-9), "{l}");
        assert!(close(&l["area_mm2"], 200.0, 1e-6) && close(&l["perimeter_mm"], 60.0, 1e-6), "{l}");
        assert_eq!((l["islands"].as_u64(), l["loops"].as_u64()), (Some(1), Some(1)));
        assert!(close(&l["relative_time"], 195.0, 1e-6), "{l}");
    }
    assert!(close(&b["total_relative_time"], 25.0 * 195.0, 1e-5));
    assert!(b["jumps"].as_array().unwrap().is_empty(), "{}", b["jumps"]);
    let starts = b["island_starts"].as_array().unwrap();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0]["on_bed"], true);
    assert!(close(&starts[0]["level_mm"], 0.0, 1e-4));
}

/// A 20 × 10 × 2 base with a 5 × 5 tower to 5: layer 10 (z 2.1) drops from 200 to 25 mm², a
/// ratio of -0.875, and its time from 195 to 2 × 20 + 25 × 0.15 / 0.4 = 49.375.
#[test]
fn a_tower_on_a_base_drops_its_area_where_the_base_ends() {
    let mut s = Session::default();
    block(&mut s, [20.0, 10.0, 2.0], [0.0, 0.0, 0.0], "new");
    block(&mut s, [5.0, 5.0, 3.0], [0.0, 0.0, 2.0], "join");
    let r = run(&mut s, "inspect.layers", json!({"body": "Part"}));
    let jumps = r["bodies"][0]["jumps"].as_array().unwrap().clone();
    assert_eq!(jumps.len(), 2, "{jumps:?}");
    let area = jumps.iter().find(|j| j["kind"] == "area_decrease").unwrap();
    assert_eq!(area["layer"], 10);
    assert!(close(&area["from"], 200.0, 1e-6) && close(&area["to"], 25.0, 1e-6) && close(&area["ratio"], -0.875, 1e-9));
    let time = jumps.iter().find(|j| j["kind"] == "time_decrease").unwrap();
    assert!(close(&time["to"], 49.375, 1e-6), "{time}");
}

/// Two towers joined at the top, the second one's foot at z = 3.03 in the air: it starts an island
/// off the bed at 3.03, in layer 15 (z 3.1), and the island count goes 1 → 2 there and 2 → 1 where
/// the bridge joins them (layer 40, z 8.1).
#[test]
fn a_tower_hanging_from_a_bridge_starts_an_island_in_the_air() {
    let mut s = Session::default();
    block(&mut s, [5.0, 5.0, 10.0], [0.0, 0.0, 0.0], "new");
    block(&mut s, [5.0, 5.0, 6.97], [10.0, 0.0, 3.03], "join");
    block(&mut s, [15.0, 5.0, 2.0], [0.0, 0.0, 8.0], "join");
    let r = run(&mut s, "inspect.layers", json!({"layer_height_mm": 0.2}));
    let b = &r["bodies"][0];
    let starts = b["island_starts"].as_array().unwrap();
    assert_eq!(starts.len(), 2, "{starts:?}");
    let air = &starts[1];
    assert_eq!((air["layer"].as_u64(), air["on_bed"].as_bool()), (Some(15), Some(false)));
    assert!(close(&air["level_mm"], 3.03, 1e-4) && close(&air["location"][0], 12.5, 1e-6), "{air}");
    let islands: Vec<(u64, f64, f64)> = b["jumps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|j| j["kind"] == "islands")
        .map(|j| (j["layer"].as_u64().unwrap(), j["from"].as_f64().unwrap(), j["to"].as_f64().unwrap()))
        .collect();
    assert_eq!(islands, vec![(15, 1.0, 2.0), (40, 2.0, 1.0)]);
    assert_eq!(b["max_islands"], 2);
}

/// Along +X the 20 × 10 × 5 block prints in 100 layers of the 50 mm² end face.
#[test]
fn a_block_printed_along_x_has_its_end_face_in_every_layer() {
    let mut s = Session::default();
    block(&mut s, [20.0, 10.0, 5.0], [0.0, 0.0, 0.0], "new");
    let r = run(&mut s, "inspect.layers", json!({"print_direction": "X"}));
    let layers = r["bodies"][0]["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 100);
    assert!(layers.iter().all(|l| close(&l["area_mm2"], 50.0, 1e-6) && close(&l["perimeter_mm"], 30.0, 1e-6)));
    assert_eq!(r["print_direction"], json!([1.0, 0.0, 0.0]));
}

/// Skins 20 mm long and 2 mm tall with 0.4 mm lines (w): 1.0 mm (2.5 w) prints as two beads that
/// close; 1.2 mm (3 w) as three, an open bead; 0.6 mm (1.5 w) is under 1.7 w, too thin for two.
/// The 20 × 10 block has no wall under 8 w, so no hint.
#[test]
fn a_skin_is_read_for_its_beads() {
    for (t, beads, hint) in [(1.0, 2, "clean"), (1.2, 3, "odd_beads"), (0.6, 1, "too_thin")] {
        let mut s = Session::default();
        block(&mut s, [20.0, t, 2.0], [0.0, 0.0, 0.0], "new");
        let r = run(&mut s, "inspect.layers", json!({}));
        for l in r["bodies"][0]["layers"].as_array().unwrap() {
            assert!(close(&l["thinnest_wall_mm"], t, 1e-6), "{t}: {l}");
            assert_eq!((l["beads"].as_u64(), l["bead_hint"].as_str()), (Some(beads), Some(hint)), "{t}: {l}");
        }
    }
    let mut s = Session::default();
    block(&mut s, [20.0, 10.0, 1.0], [0.0, 0.0, 0.0], "new");
    let r = run(&mut s, "inspect.layers", json!({}));
    assert!(r["bodies"][0]["layers"].as_array().unwrap().iter().all(|l| l.get("bead_hint").is_none()), "{r}");
}

/// The bead rule at its edges, in line widths: 1.7 and 2.8 are two beads, 3.4 three, 3.6 four.
#[test]
fn the_bead_rule_has_two_beads_from_one_point_seven_to_two_point_eight_lines() {
    use crate::schema::print_layers::BeadHint;
    let w = 0.4;
    for (lines, n, hint) in [
        (0.5, 0, BeadHint::TooThin),
        (1.69, 1, BeadHint::TooThin),
        (1.7, 2, BeadHint::Clean),
        (2.8, 2, BeadHint::Clean),
        (3.4, 3, BeadHint::OddBeads),
        (3.6, 4, BeadHint::Clean),
        (5.0, 5, BeadHint::OddBeads),
    ] {
        assert_eq!(super::beads(lines * w, w), (n, hint), "{lines}");
    }
}

#[test]
fn settings_out_of_range_and_missing_bodies_are_refused() {
    let mut s = Session::default();
    assert!(s.execute("inspect.layers", &json!({})).is_err(), "nothing to measure");
    block(&mut s, [2.0, 2.0, 2.0], [0.0, 0.0, 0.0], "new");
    for p in [
        json!({"layer_height_mm": 0}),
        json!({"layer_height_mm": 1e-9}),
        json!({"line_width_mm": -1}),
        json!({"walls": 0}),
        json!({"infill": 2}),
        json!({"jump_ratio": 0}),
        json!({"print_direction": [0, 0, 0]}),
        json!({"body": "Nope"}),
    ] {
        assert!(s.execute("inspect.layers", &p).is_err(), "{p}");
    }
}
