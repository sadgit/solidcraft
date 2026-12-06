//! Chine (`surface.chine`) adds a feature type, `surface_chine`: the `body` and the `face` it
//! rebuilds (a face pick), the girth parameter `at` the chine runs at and which parameter crosses
//! it (`girth`, `u` or `v`), the `axis` positions along its run are measured on, the sharp range
//! (optional `sharp_from`, `sharp_to`), the `setback` at the ends of the run and its `law`
//! (`power` with `power`, or `smootherstep`), and an optional matched section (`match_at`,
//! `match_length`). Older designs have no such feature and need no rewrite. The last release
//! warns about the newer format number, opens the design and keeps the feature it cannot read as
//! it came (`crates/doc/src/newer_file.rs`).
