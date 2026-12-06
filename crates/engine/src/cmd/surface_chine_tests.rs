//! `surface.chine` on a synthetic V-section hull built here from its own numbers: the run along
//! X from 0 to 100, each section a straight bottom from the keel to the chine and a straight
//! topside from the chine to the sheer, the chine drawn as two nearly coincident control rows.

use serde_json::Value;
use solidcraft_derive::json;
use solidcraft_doc::FeatureKind;

use crate::Session;
use crate::kernel::nets::SplineNet;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

fn error(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} should fail: {v}"),
        Err(e) => e.to_string(),
    }
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// `a` moved `d` along the unit direction from `from` to `to`.
fn toward(a: [f64; 3], from: [f64; 3], to: [f64; 3], d: f64) -> [f64; 3] {
    let v = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [a[0] + v[0] / n * d, a[1] + v[1] / n * d, a[2] + v[2] / n * d]
}

/// The hull's net: 10 rows across, 6 columns along X, cubic both ways; rows 4 and 5 lie 0.025
/// before and after the chine on the bottom and topside lines.
fn hull() -> SplineNet {
    let (rows, cols) = (10, 6);
    let mut points = vec![[0.0; 3]; rows * cols];
    for j in 0..cols {
        let x = 20.0 * j as f64;
        let keel = [x, 0.0, -6.0 + 0.02 * x];
        let chine = [x, 10.0 + 0.05 * x, 2.0 + 0.01 * x];
        let sheer = [x, 12.0 + 0.06 * x, 14.0];
        let near_b = toward(chine, chine, keel, 0.025);
        let near_t = toward(chine, chine, sheer, 0.025);
        for i in 0..5 {
            points[i * cols + j] = lerp(keel, near_b, i as f64 / 4.0);
        }
        for i in 5..10 {
            points[i * cols + j] = lerp(near_t, sheer, (i - 5) as f64 / 4.0);
        }
    }
    let uniform = |count: usize| -> Vec<f64> {
        let spans = count - 3;
        let mut k = vec![0.0; 4];
        k.extend((1..spans).map(|s| s as f64 / spans as f64));
        k.extend([1.0; 4]);
        k
    };
    SplineNet { degree: [3, 3], count: [rows, cols], knots: [uniform(rows), uniform(cols)], points }
}

/// A session holding the hull as an imported surface body `Hull`, and a point on its face.
fn session() -> (Session, [f64; 3]) {
    let net = hull();
    let (body, _) = crate::kernel::nets::sheet_of_nets(std::slice::from_ref(&net), 1e-6).unwrap();
    let step = solidcraft_kernel::step_export(&[&body], "synthetic hull").unwrap();
    let mut s = Session::default();
    let id = s
        .doc_mut()
        .add_feature(
            FeatureKind::Import {
                file: "hull.step".into(),
                step: step.into(),
                components: vec![],
                skip: Vec::new(),
                records: None,
                body_index: None,
            },
            Some("Hull"),
        )
        .unwrap();
    s.doc_mut().feature_mut(id).unwrap().body_names = vec!["Hull".into()];
    s.refresh();
    assert!(s.model.result(id).unwrap().error.is_none());
    let at = crate::kernel::nets::net_eval(&net, &[[0.2, 0.5]]).unwrap()[0][0];
    (s, at)
}

fn faces(s: &Session) -> usize {
    s.model.state().body("Hull").unwrap().body.face_count()
}

/// Sharp over the whole run, then a fade from X = 40 with a 1.5 setback at X = 0: the reply
/// reports the faces, a closed chine edge and the crease; editing the feature's inputs rebuilds
/// it, and undo puts the hand-made face back.
#[test]
fn a_hand_made_chine_becomes_a_real_one_and_follows_its_inputs() {
    let (mut s, at) = session();
    let r = run(&mut s, "surface.chine", json!({"body": "Hull", "face": at, "at": 0.5, "name": "Chine1"}));
    let report = &r["report"];
    assert_eq!(report["faces"].as_u64(), Some(2), "{r}");
    assert_eq!(faces(&s), 2);
    assert!(report["joint_gap"].as_f64().unwrap() < 1e-9, "{r}");
    let crease = report["crease_angle"].as_array().unwrap();
    assert!(crease[0].as_f64().unwrap() > 30.0 && crease[1].as_f64().unwrap() < 90.0, "{r}");
    assert!(report["max_deviation"].as_f64().unwrap() < 0.1, "{r}");

    run(
        &mut s,
        "timeline.redefine",
        json!({"feature": "Chine1", "command": "surface.chine", "params": {"body": "Hull", "face": at, "at": 0.5, "sharp_from": 40, "setback": 1.5}}),
    );
    assert_eq!(faces(&s), 5, "the fade adds a blend between the bottom and the topside");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(faces(&s), 2);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(faces(&s), 1);
}

/// A matched section: the reply says how far the result is from the face there.
#[test]
fn a_matched_section_is_reported() {
    let (mut s, at) = session();
    let r = run(
        &mut s,
        "surface.chine",
        json!({"body": "Hull", "face": at, "at": 0.5, "sharp_from": 70, "setback": 1, "law": "smootherstep", "match_at": 20, "match_length": 50}),
    );
    assert!(r["report"]["match_error"].as_f64().unwrap() < 1e-6, "{r}");
    assert!(r["report"]["match_angle"].as_f64().unwrap() < 1e-4, "{r}");
}

/// Refusals say why, and leave the face as it was.
#[test]
fn bad_chines_are_refused() {
    let (mut s, at) = session();
    for (p, words) in [
        (json!({"body": "Nope", "face": at, "at": 0.5}), "no body"),
        (json!({"body": "Hull", "face": [1, 2], "at": 0.5}), "`face`"),
        (json!({"body": "Hull", "face": at}), "`at`"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "girth": "w"}), "girth"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "law": "cubic"}), "law"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "power": 1}), "`power`"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "sharp_from": 60, "sharp_to": 40}), "start before it ends"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "setback": -1}), "`setback`"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "match_at": 30}), "both"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "sharp_from": 50, "setback": 40}), "fold"),
        (json!({"body": "Hull", "face": at, "at": 0.5, "sharp_from": 150}), "Chine"),
    ] {
        let e = error(&mut s, "surface.chine", p.clone());
        assert!(e.contains(words), "{p}: {e}");
        assert_eq!(faces(&s), 1, "{p}");
    }
    run(&mut s, "solid.box", json!({"corner": [200, 0, 0], "length": 10, "width": 10, "height": 10, "body_name": "Block"}));
    let e = error(&mut s, "surface.chine", json!({"body": "Block", "face": [205, 5, 10], "at": 0.5}));
    assert!(e.contains("B-spline"), "{e}");
}
