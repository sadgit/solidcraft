use serde_json::json;

use super::{PrintThrough, PrintThroughParams};
use crate::Session;
use crate::schema::tests::{assert_keys, conforms};
use crate::schema::{ParamCheck, input_schema_for, output_schema_for};

#[test]
fn schemas_and_the_key_check_agree() {
    assert_keys(
        input_schema_for::<PrintThroughParams>(),
        &["bodies", "body", "fuse_gap_mm", "layer_height_mm", "line_width_mm", "max_start_angle_deg", "min_taper_deg", "print_direction"],
    );
}

/// The contract takes what the input schema allows: each call's check finds no issue exactly
/// when the call matches the schema.
#[test]
fn the_check_takes_what_the_schema_allows() {
    let schema = input_schema_for::<PrintThroughParams>();
    let schema = schema.as_value();
    for (p, takes) in [
        (json!({}), true),
        (json!({"body": "Skin"}), true),
        (json!({"bodies": ["Skin", "Rib"], "line_width_mm": 0.45, "fuse_gap_mm": 0.1}), true),
        (json!({"print_direction": [0, 1, 0], "layer_height_mm": 0.1, "max_start_angle_deg": 40, "min_taper_deg": 15}), true),
        (json!({"print_direction": [0, 1]}), false),
        (json!({"line_width_mm": "wide"}), false),
        (json!({"bodies": 3}), false),
        (json!({"colour": "red"}), false),
    ] {
        let issues = crate::schema::issues("inspect.print_through", &p);
        assert_eq!(issues.is_empty(), takes, "{p}: {issues:?}");
        assert_eq!(conforms(schema, schema, &p), takes, "{p}");
    }
}

/// `inspect.print_through` replies with `PrintThrough`: a skin with a web of one line, a pad that
/// starts abruptly and a rib 0.2 mm off it, so cards of several kinds are filled. In Warn, without
/// warnings.
#[test]
fn print_through_replies_match_its_output_schema() {
    let schema = output_schema_for::<PrintThrough>();
    let schema = schema.as_value();
    let mut s = Session { param_check: ParamCheck::Warn, ..Session::default() };
    let boxed = |s: &mut Session, p: serde_json::Value| s.execute("solid.box", &p).unwrap_or_else(|e| panic!("{e}"));
    boxed(&mut s, json!({"length": 20, "width": 1.2, "height": 6, "body_name": "Skin"}));
    boxed(&mut s, json!({"length": 6, "width": 1.2, "height": 2, "corner": [2, 1.2, 3], "operation": "join"}));
    boxed(&mut s, json!({"length": 0.4, "width": 4, "height": 6, "corner": [14, 1.2, 0], "operation": "join"}));
    boxed(&mut s, json!({"length": 0.8, "width": 4, "height": 6, "corner": [17, 1.4, 0], "operation": "new", "body_name": "Rib"}));
    let r = s.execute("inspect.print_through", &json!({})).unwrap_or_else(|e| panic!("{e}"));
    assert!(conforms(schema, schema, &r), "{r} doesn't match {schema}");
    assert!(r.get("param_warnings").is_none(), "{r}");
    assert!(r["findings"].as_array().is_some_and(|a| a.len() >= 3), "{r}");
}
