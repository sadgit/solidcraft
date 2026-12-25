## Change

A fillet slightly larger than the chamfer it runs along now builds where a second chamfer meets the first at the end of that edge. It was refused at some radii and built at others: on a 40 × 30 × 20 mm block with two 0.5 mm chamfers, 1.708 and 1.72 mm were refused and 1.707 and 1.73 mm built.

Such a fillet runs past the chamfer and meets the wall below by a hair, 0.0001 mm or less at these radii. Two steps of the crease trim (`trim_at_creases.rs` in solidcore-blend) now handle that at the second chamfer:

- **Moving the chamfer's edge onto the fillet's border** (`move_edge_onto_crease`) is left out where it would pull a corner away from an edge that stays, here the second chamfer's lower edge. The border is then drawn as it is wherever such a move is not possible. Before, the edge was moved and the result refused.
- **A very short piece of the border that lies on one wall** is no longer drawn on the wall beside it as well (`leaves_for_another_face`). That test allows ten times the trim's tolerance, so a piece as short as that passed for both walls, whatever its direction.

Fixes @@ISSUE@@

Changes a default: no

**Not covered:** some refusals remain where the fillet's edge is rounded together with another edge, for example at 1.745 mm on the block above. There the short piece is lost in an earlier step. They are refused as before, not built wrong.

## Validation

- **New test**, `a_round_a_little_past_a_chamfer_builds_where_another_chamfer_ends_it`: eight radii from 1.7 to 1.85 mm, with another edge of the block rounded in the same step. Each result passes the full check, and from 1.708 mm on the volume taken off agrees with its closed form to 1e-6 (relative). Five of these radii are refused on main at 58411e5f98.
- **300 combinations** of radius (1.708 to 1.85 mm), scale (0.1 to 10), one or two chamfers, and one or two rounded edges: 63 refused before, 11 now. All 11 were refused before, and every volume that was built before is the same to 1e-6 mm³.
- **700 generated parts** with bosses, pockets and earlier blends, each built as drawn and then turned, moved, mirrored and scaled: the part this was found on was refused in some positions and scales and now builds in all of them, with the same volume. At a tenth of its size the step is 0.00001 mm, below the tolerance, so it has one edge fewer there. No other part's answers changed.
- **3,000 generated convex solids** against their closed-form volume: the same cases pass and fail as before.
- **The kernel's blend tests** (`cargo test -p solidcore-ops --test ops blend`): 803 passed, 6 ignored, none failed.
- **solidcore-blend's unit tests:** 1,062 passed.
- **Clippy** with warnings as errors on solidcore-blend and the `ops` tests, `cargo fmt --check` and `scripts/test-result-versions-pending.sh`: clean.
- **Not run:** the full `cargo xtask ci`, the recorded results (`goldens`) and the SolidCraft workspace's own tests.

**Result changes:** a design saved with such a refused fillet builds when it is computed again. The two `result_versions/pending` files declare this.

## Screenshots of the behavior (when observable)

Before and after pictures will be added before this leaves draft.

## Integration status

Based on main at 58411e5f98 (25 December 2026). It merges with main at 0b976da3bc without conflicts, not rebuilt there. No other open PR was found for this. #40148 and this one can go in either order.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_0141afn9BsaQJTJ5vF6wJku4
