# surface.chine: status (paused 2026-12-06)

The work is in branch `feat/surface-chine`, commit 57ad61407b. It is stacked on feat/control-net-check (#26531). Backed up to the fork (sadgit/solidcraft) on 2026-12-23; there is no PR.

## What works
- The feature-chine tests pass (6 of 6): a sharp chine, the fade law, the blend that collapses to the corner, a matched section (error < 1e-6), the refusals, and a face whose girth is v.
- The solidcore tests pass: srf_fit_held (3) and spline_nets (3). Clippy and fmt are clean on both.
- The engine tests pass: surface_chine (3: build, redefine and undo, match report, refusals) and the schema tests (2).
- The doc tests pass: 2309, plus the 3 walk goldens after blessing them.
- Clippy -D warnings is clean on feature-chine, kernel-api, kernel, doc, engine and xtask.
- These CI steps pass when run by hand: fmt, assets, icons, licences, lists, skills, layers, ui-containers, mesh-decisions, app-geometry, ui-text-ids, i18n --check, kernel-cases --coverage and test-format-pending.sh.

## What's left
1. Run the full tests of engine, kernel, kernel-api and xtask. I stopped this run when the work was paused. The engine run includes `hostile_params_never_panic`.
2. Run `cargo xtask wasm` and `web-offline-test`.
3. Run `cargo xtask ci` from a shell whose `bash` is Git Bash. In this setup it finds the WSL bash, which fails on `set -o pipefail` in test-format-pending.sh.
4. Push to `fork`, open a draft PR against main and comment on #26034. The PR body draft is in the scratchpad (pr-body.md). It cites #13771, #9, #17436, #22728 and #13618.

## Next step
Item 1, then items 2 to 4.

## Estimate
About 1.5 to 2 hours, most of it build time. Add an hour if the full engine run turns up failures.
