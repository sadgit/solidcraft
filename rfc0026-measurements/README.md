# RFC 0026: corrected, reproducible module-size numbers

Prepared 2026-12-07 for the discussion on tangency-labs/solidcraft PR #27597 (RFC 0026). Read-only analysis; nothing was built with the SolidCraft workspace.

## 1. Summary

1. **The revised RFC's line figures reproduce.** The RFC head `f69380d55d` (2026-12-07 01:29 UTC) already switched to `syn`-based removal of test items. Measured independently at its stated commit `bb9874de54`, 6 of its 7 line figures match exactly or within 0.3% (table in §3).
2. **The import figures do not line up with the RFC's own limit.** The RFC reports "167 files import more than 30 items" while the proposed limit is 40. At 40, `use` alone puts 79 files over (current main).
3. **The inline-path figures cannot be reproduced from the RFC's wording.** The RFC gives `viewport.rs` 452 and `dialogs.rs` 359 distinct inline `crate::` paths. Three readings of the rule give 590/431 (distinct full paths, token scan), 573/371 (distinct full paths, `syn` path visitor, macro bodies not seen) and 153/125 (distinct modules, which is what the RFC table literally says: "distinct `crate::module` paths").
4. **The choice of inline rule changes the size of the first ratchet list by a third.** Over either limit on current main: 143 files (4.8%) if inline paths count as distinct modules, 194 files (6.5%) if they count as distinct full paths. The RFC's "68 files (about 2%)" is the line limit only.
5. **The earlier baseline (135 files, 4.4%, at `cd316be3f3`) is withdrawn.** Its script cut each file at the first column-0 `#[cfg(test)]`, which is often an early test-only helper rather than the test module. It recorded `ui-egui/src/viewport.rs` as 25 lines (the true figure is 11,376 code lines) and `doc/src/eval.rs` as 2,564 lines (24,163). The 135 figure happened to sit close to the corrected number by coincidence of offsetting errors and should not be quoted.

## 2. Method

| Item | Value |
|---|---|
| Source | upstream `tangency-labs/solidcraft` main at `feb7a6ceaafe7c436fd439ac3932cfeb60b3b636` (2026-12-07 10:46 UTC); reproduction at the RFC's `bb9874de54e0dc79404ce222e5bd40beecd26fd7` (2026-12-07 00:13 UTC, 908 commits earlier) |
| Tool | `modsize` (this folder, `modsize/src/main.rs`), Rust, `syn` 2.0.119 + `proc-macro2` 1.0.107 with `span-locations`; `Cargo.lock` included |
| Scope | `.rs` files under `crates/` (the RFC's scope). Paths containing `tests/`, `benches/`, `examples/`, `target/` skipped |
| Test-only files | Files reachable only through a test-gated `mod x;` (module tree resolved with Rust's path rules and `#[path]`), transitively. Crate roots and `build.rs` are never skipped. 916 files skipped on current main, of which 12 are not named `tests.rs`/`*_test(s).rs` (e.g. `ui-egui/src/test_support.rs`, `io/src/mutate.rs`) |
| Test-only code | Any item, impl/trait/foreign item, `let`, field, variant, match arm, struct-literal field or statement expression whose attributes include `#[test]`, or `#[cfg(p)]` where `p` can only be true under `test` (`test`, `all(.., test, ..)`, `any` of such). 1,451 files had something removed; 103 removals used a compound predicate rather than plain `cfg(test)` |
| Lines (sloc) | Lines carrying at least one non-comment token after removal. Doc comments are comments; lines inside a multi-line string literal count |
| Use items | Leaves of module-level `use` trees (file root and inline modules), not `pub`/`pub(..)` re-exports; `{a, b}` = 2; glob = 1. `use` inside function bodies counted separately (1,869 leaves on main, not in the figure) |
| Inline paths | Token scan for `crate :: a :: b ...` outside `use` items, macro bodies included. Reported as distinct full paths and as distinct module prefixes (last segment dropped) |
| Exempt | Facade files (only `pub use` and `mod x;`): 21. Files with "generated" in a leading `//` comment: 17, of which only `ui-kit/src/preferences_figure_data.rs` (a data table) would otherwise be over a limit |

The private-only use count is an inference from reproduction: it gives `engine/src/cmd/sketch.rs` 152, exactly as the RFC states; counting `pub use` as well gives 153.

## 3. Reproduction of the RFC's figures at `bb9874de54`

| RFC §2/§4 figure | RFC | This tool | Note |
|---|---|---|---|
| Files | 2,979 | 2,959 | 20 fewer: test-only module files with other names, probably counted by the RFC |
| Median lines | 145 | 145 | exact |
| Files > 2,000 lines | 68 | 68 | exact |
| Files > 5,000 lines | 10 | 10 | exact |
| `doc/src/eval.rs` | 23,832 | 23,852 | +0.08% |
| `ui-egui/src/viewport.rs` | 11,300 | 11,337 | +0.3% |
| `ui-egui/src/dialogs.rs` | 11,007 | 11,007 | exact |
| `engine/src/cmd/sketch.rs` imports | 152 | 152 | exact (use only, no `pub use`) |
| Files importing > 30 (use only) | 167 | 164 (166 without exemptions) | the RFC's limit is 40, not 30 |
| Files over the import limit (40) | 188 | 178 (use + distinct inline full paths) | closest reading; 118 if inline counts modules |
| `viewport.rs` inline paths | 452 | 590 full / 573 syn / 152 modules | not reproduced |
| `dialogs.rs` inline paths | 359 | 424 full / 365 syn / 122 modules | not reproduced |

The small line differences are consistent with different handling of comment-only or delimiter-only lines; I did not have the RFC's script to confirm. Issue #27595 ("details in #27595") could not be read from this environment, so the RFC's exact inline rule is unknown to me.

## 4. Current main (`feb7a6ceaa`), 2,997 files

| Measure | Value |
|---|---|
| Median / mean code lines | 143 / 347 |
| Total code lines | 1,039,045 |
| Files > 2,000 lines | 68 (2.3%); > 5,000: 10 |
| Globs (`use ...::*`) | 795 in 702 files |

Files over the 40-item import limit (facades and generated files exempt), and over either limit, by inline rule:

| Import rule | > 30 | > 40 | Over either limit |
|---|---|---|---|
| A. `use` only | 166 | 79 (2.6%) | 124 (4.1%) |
| B. `use` + distinct inline full paths | 322 | 180 (6.0%) | 194 (6.5%) |
| C. `use` + distinct inline modules (RFC wording) | 244 | 120 (4.0%) | 143 (4.8%) |
| D. Distinct source modules (`use` + inline) | 44 | 22 (0.7%) | 71 (2.4%) |

Under B, 101 of the 180 files are over only because of inline paths. Over either limit, by crate (rule C): engine 55, ui-egui 37, doc 20, kernel-solidcore 6, ui-kit 6, sketch 4, io 3, render 2, others 10.

### Largest by code lines

| Code lines | Physical | Use | Inline paths | Inline modules | File (`crates/`) |
|---|---|---|---|---|---|
| 24,163 | 32,347 | 50 | 347 | 98 | doc/src/eval.rs |
| 11,376 | 26,787 | 50 | 590 | 153 | ui-egui/src/viewport.rs |
| 11,051 | 15,680 | 46 | 431 | 125 | ui-egui/src/dialogs.rs |
| 6,986 | 8,887 | 99 | 22 | 8 | engine/src/cmd/features.rs |
| 6,455 | 9,055 | 32 | 122 | 47 | doc/src/document.rs |
| 5,825 | 6,932 | 152 | 20 | 9 | engine/src/cmd/sketch.rs |
| 5,615 | 11,402 | 71 | 10 | 3 | engine/src/cmd/component_link.rs |
| 5,194 | 6,975 | 11 | 3 | 3 | engine/src/lib.rs |
| 5,193 | 6,723 | 13 | 31 | 17 | ui-egui/src/lib.rs |
| 5,187 | 10,229 | 7 | 13 | 4 | viewport-gpu/src/view.rs |
| 4,958 | 5,977 | 79 | 4 | 3 | engine/src/cmd/sketch_modify.rs |
| 4,829 | 6,467 | 23 | 70 | 20 | doc/src/project.rs |

### Largest by `use` items (non-facade)

| Code lines | Use | Source modules | Inline paths | Inline modules | File (`crates/`) |
|---|---|---|---|---|---|
| 2,338 | 174 | 38 | 41 | 10 | engine/src/cmd/drawing_view.rs |
| 5,825 | 152 | 21 | 20 | 9 | engine/src/cmd/sketch.rs |
| 1,493 | 121 | 13 | 17 | 9 | engine/src/cmd/inspect.rs |
| 3,708 | 120 | 43 | 49 | 13 | engine/src/drawing_scene.rs |
| 1,029 | 110 | 24 | 7 | 4 | doc/src/weld_build.rs |
| 6,986 | 99 | 14 | 22 | 8 | engine/src/cmd/features.rs |

`drawing_view.rs` imports more than `sketch.rs`, which the RFC names as the example.

## 5. Suggested RFC changes

`rfc0026-numbers.patch` (applies cleanly to `refs/pull/27597/head` = `f69380d55d`) does four things:

1. Moves §2 to `feb7a6ceaa` and the figures above.
2. States the import count against the 40 limit, and names `drawing_view.rs` (174) alongside `sketch.rs`.
3. Makes §4's rule exact: test-only files and compound `cfg` predicates, `pub use` excluded, globs = 1, inline paths counted as distinct modules (the RFC's existing wording), macro bodies included.
4. Replaces "68 files (about 2%)... 188 over the import limit" with the union, 143 files (4.8%), and the 194 figure under the per-path rule, pointing at §9 Q2.

The patch says the tool and commands are in #27595. That is only true once the tool is posted there (or committed as a draft `xtask` step 1).

## 6. CI cost (maintainer question on the PR)

bherbruck put the PR on hold (`status:decision`) and wrote that the proposed checks "would also make CI run more", so he wants their cost first.

**How upstream CI runs the existing ratchets** (`.github/workflows/ci.yml` at `feb7a6ceaa`): the "Format and repository checks" job (`checks`, `blacksmith-4vcpu-ubuntu-2404`, 25 min timeout) runs on every non-draft PR, with no path filter. It checks out with `fetch-depth: 2`, merges today's main (`.github/actions/merge-main`) and runs about 20 `cargo xtask` steps in sequence, including `cargo xtask layers`. The kernel-coupling ratchet in that step judges against the merge base through `find_base`/`pick_base` (`xtask/src/kernel_coupling.rs:255-294`). It gates on PRs and merge batches and only warns on main. `xtask/Cargo.toml` already depends on `syn` (`visit`) and `proc-macro2` (`span-locations`).

**Measured cost** (prototype, single-threaded, 4-vCPU container, no build):

| What is parsed | Time |
|---|---|
| All 2,997 files in `crates/`, 3 runs | 29.2 to 34.0 s |
| Changed `.rs` files only, base and head, 61 random PRs from the last 500 merges | median 0.24 s, p90 1.33 s, max 3.4 s |
| Largest of the 500 (239 changed files) | 1.9 s |
| `doc/src/eval.rs` alone / `engine/src/cmd/sketch.rs` alone | 0.61 s / 0.15 s |

Changed-file distribution over the last 500 first-parent merges on main (2026-12-06 05:48 to 2026-12-07 10:46 UTC; `crates/**/*.rs`, added/modified/renamed, outside `tests/`, `benches/`, `examples/`): 120 changed none, median 3, p90 12, p99 60, max 239.

**How to keep the cost down:**

1. Judge only the changed files against the merge base, reusing `find_base`. Regenerate the full list only on main or nightly.
2. Add one step to the existing `checks` job, not a new job: there is no new runner, no cache and no workspace build. Marginal compile cost is one `xtask` module.
3. Exit early when no `crates/**/*.rs` file changed (24% of merges).
4. Warn-only first, then gate.
5. Keep the clone check (1c) out of the per-PR path until 1 and 1b have run for a while. It is the only proposed check whose cost scales with the workspace rather than the diff.

Inference, not measured: a production `xtask` would be faster than this prototype. The bottleneck is not range lookups: replacing them with a binary search left the time unchanged and the output byte-identical. Per-token span lookups in `proc-macro2`'s `span-locations` fallback are the likely cause, but I did not profile this.

## 7. Limitations

- No `cargo` build of SolidCraft; the module tree is resolved from source text. A file excluded by a `cfg(feature)` that is never enabled is still counted.
- Inline-path counting is a token scan, so a `crate::` inside a macro call counts even if the macro discards it.
- The "generated" exemption is a comment heuristic; it changes the over-limit count by one file.
- The numbers move daily: 908 commits landed between the RFC's snapshot and this one, and over-limit files grew from 192 to 194 under rule B in that time.

## 8. Reproduce

```sh
git clone https://github.com/tangency-labs/solidcraft && cd solidcraft
git checkout feb7a6ceaafe7c436fd439ac3932cfeb60b3b636
cargo run --release --manifest-path /path/to/modsize/Cargo.toml -- "$PWD" crates apps > measurements.tsv
python3 /path/to/summarise.py measurements.tsv   # crates/ only, all tables above
```

Files in this folder: `modsize/` (tool), `summarise.py`, `measurements-feb7a6ceaa.tsv`, `measurements-bb9874de54.tsv` (`crates/` and `apps/`; the summaries use `crates/` only), `rfc0026-numbers.patch`, `draft-pr-comment.md`.
