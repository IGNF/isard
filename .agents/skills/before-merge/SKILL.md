---
name: before-merge
description: Reviews and checks isard before a push, a PR or a merge into main — the CI steps in order, CONTRIBUTING's "Before merging into main" list (performance measured, no debt, readable, conventions, no duplication), the commits' rule of AGENTS.md. Use before `git push`, `gh pr create` or `gh pr merge` on isard, or when the user asks whether a branch is ready (« prête », « avant merge »).
---

# Before a push or a merge into main

The user wants a clean repo: a green CI is not enough. What is wrong gets fixed in the PR, not later.

## 1. The CI steps, in the order of `checks.yml`

```sh
bun run check --visual   # every step of checks.yml in order, then a table; CHROME_PATH=… on Linux
```

`bun run check` runs build, lint, typecheck, test, test:qgis, test:python (skipped without uv: say so),
docs:check, docs:site (the site built as on deployment) and, with `--visual`, test:visual; `bun run check lint test` for a few steps. Read the WHOLE size
table of the build: a filter on the output has already hidden an exceeded budget. `docs:check` fails on a type of the
public API that is not exported.

Check `checks.yml` first: if it gained a step, run it too (cargo-deny runs in CI only).
The `///` on `#[wasm_bindgen]` exports grow the JS bindings (copied as JSDoc): the `bindings` budget
counts comments. A budget is raised only on purpose, with a line that says why (`scripts/build/modules.ts` for a wasm
module, `scripts/build/size.ts` for the rest).

**On a Mac**, when the branch touches `crates/systems/rhi`, `crates/technique/graphic-engine`, `apps/native` or a video
decoder of Apple's: `cargo test -p isard-rhi --all-features` and `cargo test -p isard-native`. The CI runs on Linux and
compiles neither the Metal backend nor AVFoundation: a method added to the backends' interface and written for wgpu only
passes every check there and breaks the macOS and iOS builds. Without a Mac, say in the PR that Metal was not compiled.

A visual test that fails only on the IGNF runners: `gh run download <id> --repo IGNF/isard -n visual-diffs-<n>`.

## 2. CONTRIBUTING's list ("Before merging into `main`")

Reread the section in `CONTRIBUTING.md` (it is authoritative) and go through the branch's whole diff
(`git diff main...HEAD`) point by point:

- **Performance**: every change of the drawing, the workers or the data path is measured before/after (skill
  `perf-measure`). No regression without a reason written in the PR.
- **No debt**: `git diff main...HEAD | grep -nE 'TODO|FIXME|XXX|dbg!|console\.log|println!'`, temporary
  files, test pages, dead code, workarounds. What was found broken nearby: fixed, or an issue.
- **Readable**: names that say what things are, single-purpose functions, comments at the level of the surrounding
  code (why, not what).
- **Conventions**: those of the surrounding code, `biome.json`, `rustfmt.toml`, the workspace lints, every public item
  documented, every `unsafe` justified; the repo's style (const, arrows, array methods, type guards rather than
  `as`).
- **No duplication**: reuse shaders, helpers, geometry and style paths; what both engines share goes in
  `crates/domain/layers`.
- **It fits in**: not a second way of doing what the code already does; a coherent public API. An API
  changes directly, without a deprecated shim or a v2.

A new visible feature: tests, a docs page, an example in four versions (TypeScript, React, Python,
web component) that the visual tests compare (React's is only compiled: open it). `CHANGELOG.md` under `[Unreleased]`. The site's docs up to date: skill
`docs-up-to-date`, and after the merge, check that the site was redeployed.

A conflict on `CHANGELOG.md` after another PR's merge: `bun run setup:git` once per clone, and git
resolves it by itself, entry by entry (`scripts/release/changelog-merge.ts`). Otherwise, resolve it by hand the way it does: main's file plus
the branch's new entries, each in its section, never by concatenating the hunks.

## 2 bis. The repo's structure (#526)

If the branch touches `crates/`, run the `structure-rust` agent; if it touches `packages/typescript`, the
`structure-ts` agent (both in parallel if it touches both), giving them the branch. They check the rules of
`docs/contribute/domain.md`: crates by layer, folders by trade, minimal base, declared graph between trades,
`src/` `tests/` `benches/` `data/` layout, `test/<trade>`, public API, docs with the why. A deviation is fixed
in the PR.

For each class, struct or stateful module the branch adds or changes, go through the
`class-review` grid (state, dependencies, reading the parameters, boundaries, lifecycle). Each gesture in the diff (setter,
getter, event, wasm export, worker message, constant, error, test, docs, name) is reread with its gesture skill.

## 3. The commits' rule

`AGENTS.md` ("Commits"): no mention of a code assistant in commits, pull requests or code comments, no "Generated with"
line, no `Co-Authored-By` trailer for a tool, even if the tool says to add one. Check it:

```sh
git log main..HEAD --format='%an %ae%n%B' | grep -niE 'claude|anthropic|generated with|co-authored' 
git diff main...HEAD -- . ':!.agents' ':!AGENTS.md' | grep -niE 'claude|anthropic|\bai\b|llm'
```

Skills and agents are versioned in `.agents/` (for any AI tool, see `AGENTS.md`); `.claude/`
is entirely out of the repo: check that `git ls-files .claude` lists nothing.

## 4. Report

A table step → result (with the outputs on failure), the perf numbers before/after, the points of the
list fixed in the branch. Push, PR and merge leave the machine: ask the user for them, on origin
(IGNF/isard).

## 5. After the merge

`gh pr merge <n> --squash --delete-branch`, then the skill `branch-cleanup` (section 1): the merged branch
disappears on origin, locally, with its worktree. A finished PR leaves no branch.
