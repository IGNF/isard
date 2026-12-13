---
name: document-an-api
description: How to document a public or internal element of isard (TS and Rust doc comments, wasm-facade attributes, CHANGELOG, doc site) — what the doc says, in what order, where it lives once. Use when adding or changing a function, a method, an option, an export, a constant (« documenter une API »), and before a commit that touches the public API.
---

# Document an API

## The comment

- **In English, in sentences**, on every public element (in Rust, the lint enforces it). It says, in this order:
  1. what it is or what it does, from the caller's point of view;
  2. the units and reference frames (`Mercator [0, 1]`, `degrees`, `CSS pixels`, `ms`);
  3. the default value, in parentheses: `(default 70)`;
  4. the why of a choice that is not obvious, with the figure when there is one.
- **Rust**: `# Errors` when the function returns a `Result`, `# Panics` if it can panic (to avoid).
- **`@internal`** in TS for what only the library calls: it disappears from the reference.
- **The doc does not repeat the name** (`/** The opacity */` on `opacity`). It says what the name does not say.

## A single source

- **An API declared in Rust** (the `api` module of its trade (`crates/domain/layers/src/feature_layers/api.rs`)) is documented in the Rust comment: wasm-facade carries it
  to TS, React, Python and the reference. The doc is not rewritten in the SDK.
- **A contract is documented in its type**, not in a comment next to an optional field ("set by its
  `VectorTiles`"): see `class-review`, check 3.

## Outside the code

1. **CHANGELOG.md**, section `[Unreleased]`, under `Added`, `Changed` or `Fixed`, one sentence from the user's point of
   view.
2. **The site** (guide, layer page, `docs/api.md`, example): skill `docs-up-to-date`.
3. **An architecture decision** is recorded with its why (`architecture-decision`), not in a code comment.

## Common mistakes

- A doc written in TS for an option declared in Rust: two texts that diverge.
- A missing unit ("the delay": in ms, in s?).
- A comment that tells the history ("used to be …"): that is git's job.
