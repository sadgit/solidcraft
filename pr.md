## Change

A thin triangular plate, or a pointed pyramid, can now have all its edges rounded together. Until now one pointed corner was enough for the whole fillet to be refused, at every radius: a 40 × 20 × 10 mm triangular plate took a 1 mm round on every edge, and a 40 × 15 × 10 mm one did not.

Where three equal rounds meet, a piece of a ball fills the corner. It was made as one patch, always turned from the same one of its three corners, and split into three only at very sharp corners. The changes, all in solidcore-blend's `blend_corner/ball.rs`:

- A piece is one patch only when the patch's control net passes the kernel's own surface check. Before, a net that doubled back on itself was built and the finished body was then refused.
- When it is not sound from the first corner, the other two are tried. The plate's thin end is one sound patch from its flat face. Only then is it split into three as before.
- `FarSide::is_one_arc` no longer takes a piece much too large for one patch as one. It compared the arc's middle with the circle's centre, and now compares it with the arc's ends.

This finishes what #19583 started, whose fix covers corners close to a regular tetrahedron's. No fix flag is added.

Fixes @@ISSUE@@

Changes a default: no

## Validation

- **New tests in `solidcore-ops`:** triangular plates 40 mm long and 20, 15, 12, 10 and 8 mm wide, and four pyramids, every edge rounded at 0.1 and 1 mm. Each passes the full check and agrees with its closed-form volume to 1e-11 (relative). The 40 × 15 plate at 1 mm is 2914.634 mm³. On main at 58411e5f98, these pyramids' shapes and all these plates but the 20 mm one are refused at 1 mm.
- **3,000 generated convex solids** (blocks, cones, cylinders, prisms, tetrahedra; rounds and chamfers) against their closed-form volume: 85 failed before, 34 now. The 51 that now build have the right volume, and nothing that built before fails.
- **700 generated parts** with bosses, pockets and earlier blends, each built as drawn and then turned, moved, mirrored and scaled: the same two parts depend on the position before and after, for reasons of their own.
- **The 804 `solidcore-ops` tests with `blend` in their name** pass (6 more are ignored on main too).
- **The 1,065 `solidcore-blend` unit tests** pass, three of them new: when a patch stops being sound, the wrongly accepted large piece, and the plate's thin end.
- **Clippy** (warnings denied) is clean for `solidcore-blend` and the `solidcore-ops` tests, and the format and `test-result-versions-pending.sh` checks pass.
- **Not run:** the full `cargo xtask ci`, the recorded results (`goldens`) and the SolidCraft workspace's own tests.

**Result changes:** corners that already built keep the patch they had. The two `result_versions/pending` files are there because a design whose fillet was refused may have been saved with a second choice.

**Still refused:** of the 34, 32 are parts with a very narrow face (roughly under 11°), refused with "touch only along a line" or "narrows to a point". The other two are chamfer corners that are not supported yet. Both are other causes and are not touched here.

## Screenshots of the behavior (when observable)

Before and after pictures will be added before this leaves draft.

## Integration status

Based on main at 58411e5f98 (25 December 2026). It merges with main at 26dd4cd048 without conflicts, not rebuilt there. No other open PR was found for this.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_0141afn9BsaQJTJ5vF6wJku4
