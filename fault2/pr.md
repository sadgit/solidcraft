## Change

Chamfering an upright edge that ends on a smaller round at both its ends could do nothing: the chamfer was reported as made, but the corner was still there and the volume had not changed. It now cuts the corner. On a 40 × 30 × 10 mm plate with two 1.25 mm rounds, that happened with every chamfer larger than 1.25 mm, and not on the plate's mirror image.

Such a chamfer runs on past the part at both ends, so each of its two border lines (rails) is cut twice. The kernel keeps one piece of each rail on record, and here both were pieces outside the part, which match no edge of it. The step that collects the faces to cut away then found nothing, and the chamfer's own face was dropped as unused.

Where no rail's recorded piece matches an edge of the part, that step now follows each rail straight on across its cuts to the pieces that do (`mated_rail_pieces` in solidcore-blend's `fillet_geom/p6.rs`). Where at least one rail matches, nothing changes, so blends that were cut before take the same path as before.

Fixes @@ISSUE@@

Changes a default: no

## Validation

- **New test**, `an_upright_edge_between_two_smaller_rounds_is_chamfered`: chamfers of 1.26, 1.5, 1.75, 3 and 5 mm on the plate and on its mirror image. Each passes the full check and takes off the closed-form volume to 1e-8 (relative); at 1.75 mm that is 14.3261 mm³. On main at 58411e5f98 the plate as drawn loses 0 mm³ at every one of these sizes, and its mirror image is right.
- **700 generated parts** with bosses, pockets and earlier blends, each built as drawn and then turned, moved, mirrored and scaled: two gave different answers in different positions before, one does now. The other is a refused round, a separate cause.
- **3,000 generated convex solids** against their closed-form volume: the same cases pass and fail as before.
- **The kernel's blend tests** (`cargo test -p solidcore-ops --test ops blend`): 803 passed, 6 ignored, none failed.
- **solidcore-blend's unit tests:** 1,062 passed.
- **Clippy** with warnings as errors on solidcore-blend and the `ops` tests, `cargo fmt --check` and `scripts/test-result-versions-pending.sh`: clean.
- **Not run:** the full `cargo xtask ci`, the recorded results (`goldens`) and the SolidCraft workspace's own tests.

**Result changes:** a design saved with such a chamfer gets its corner cut when it is computed again. The two `result_versions/pending` files declare this.

## Screenshots of the behavior (when observable)

Before and after pictures will be added before this leaves draft.

## Integration status

Based on main at 58411e5f98 (25 December 2026). It merges with main at 5b14efd7fd without conflicts, not rebuilt there. No other open PR was found for this. It is independent of #40117, which changes another file.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_0141afn9BsaQJTJ5vF6wJku4
