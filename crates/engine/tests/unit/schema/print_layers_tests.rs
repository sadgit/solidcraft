use serde_json::json;

use super::{PrintLayers, PrintLayersParams};
use crate::Session;
use crate::schema::tests::{assert_keys, conforms};
use crate::schema::{ParamCheck, input_schema_for, output_schema_for};

#[test]
fn schemas_and_the_key_check_agree() {
    assert_keys(
        input_schema_for::<PrintLayersParams>(),
        &["body", "infill", "jump_ratio", "layer_height_mm", "line_width_mm", "print_direction", "walls"],
    );
}

/// The contract takes what the input schema allows: each call's check finds no issue exactly
/// when the call matches the schema.
#[test]
fn the_check_takes_what_the_schema_allows() {
    let schema = input_schema_for::<PrintLayersParams>();
    let schema = schema.as_value();
    for (p, takes) in [
        (json!({}), true),
        (json!({"body": "Part"}), true),
        (json!({"print_direction": "Z", "layer_height_mm": 0.1, "line_width_mm": 0.45}), true),
        (json!({"print_direction": [0, 1, 1], "walls": 3, "infill": 0.2, "jump_ratio": 0.5}), true),
        (json!({"print_direction": [0, 1]}), false),
        (json!({"walls": "two"}), false),
        (json!({"layer_height_mm": "thin"}), false),
        (json!({"body": 5}), false),
        (json!({"colour": "red"}), false),
    ] {
        let issues = crate::schema::issues("inspect.layers", &p);
        assert_eq!(issues.is_empty(), takes, "{p}: {issues:?}");
        assert_eq!(conforms(schema, schema, &p), takes, "{p}");
    }
}

/// `inspect.layers` replies with `PrintLayers`: a part with a step and a hanging tower, so every
/// field (jumps, starts off the bed) is filled. In Warn, without warnings.
#[test]
fn print_layers_replies_match_its_output_schema() {
    let schema = output_schema_for::<PrintLayers>();
    let schema = schema.as_value();
    for p in [json!({}), json!({"print_direction": "X", "layer_height_mm": 0.5, "walls": 3})] {
        let mut s = Session { param_check: ParamCheck::Warn, ..Session::default() };
        s.execute("solid.box", &json!({"length": 5, "width": 5, "height": 10, "body_name": "Part"})).unwrap_or_else(|e| panic!("{e}"));
        s.execute("solid.box", &json!({"length": 5, "width": 5, "height": 7, "corner": [10, 0, 3], "operation": "join"}))
            .unwrap_or_else(|e| panic!("{e}"));
        s.execute("solid.box", &json!({"length": 15, "width": 5, "height": 2, "corner": [0, 0, 8], "operation": "join"}))
            .unwrap_or_else(|e| panic!("{e}"));
        let r = s.execute("inspect.layers", &p).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert!(conforms(schema, schema, &r), "{r} doesn't match {schema}");
        assert!(r.get("param_warnings").is_none(), "{p}: {r}");
        assert!(r["bodies"][0]["layers"].as_array().is_some_and(|a| !a.is_empty()), "{p}: {r}");
    }
}
