use solidcraft_derive::json;

use super::{ChineParams, ChineResult};
use crate::schema::tests::{assert_keys, assert_strict_keeps_todays_errors};
use crate::schema::{input_schema_for, output_schema_for};

#[test]
fn schema_and_the_key_check_agree() {
    assert_keys(
        input_schema_for::<ChineParams>(),
        &[
            "at",
            "axis",
            "body",
            "body_name",
            "body_names",
            "face",
            "girth",
            "law",
            "match_at",
            "match_length",
            "name",
            "participants",
            "power",
            "setback",
            "sharp_from",
            "sharp_to",
        ],
    );
    let out = output_schema_for::<ChineResult>();
    let keys = out.as_value().pointer("/properties").and_then(serde_json::Value::as_object).map(|o| o.contains_key("report"));
    assert_eq!(keys, Some(true), "{}", out.as_value());
}

/// The contract refuses what the handler refuses, with the handler's messages.
#[test]
fn strict_keeps_todays_errors() {
    assert_strict_keeps_todays_errors(&[
        ("surface.chine", json!({})),
        ("surface.chine", json!({"body": 1, "face": [0, 0, 0], "at": 0.5})),
        ("surface.chine", json!({"body": "Nope", "face": [0, 0], "at": 0.5})),
        ("surface.chine", json!({"body": "Nope", "face": [0, 0, 0], "at": "x"})),
        ("surface.chine", json!({"body": "Nope", "face": [0, 0, 0], "at": 0.5, "girth": "w"})),
        ("surface.chine", json!({"body": "Nope", "face": [0, 0, 0], "at": 0.5, "law": 3})),
    ]);
}
