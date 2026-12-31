# The API generated from Rust

An option of a layer is declared once, in Rust. [wasm-facade](https://github.com/IGNF/wasm-facade), IGN's generator, reads
the declaration and writes what each language shows of it: the TypeScript classes, the React components, the web
component's attributes, the Python methods, the reference. This page says where each piece is, how to follow one option,
and what to do if the tool is given up.

## Where things are

| | Where |
|---|---|
| The declarations | the `api.rs` files of `crates/` and `bindings/`: structs, enums and `impl` blocks with `api(…)` attributes. They are read, never compiled (`#[cfg(isard_api)]`) |
| The generator | the npm package `wasm-facade`, its version fixed in `package.json`: it reads the Rust, checks it, runs the targets |
| Its configuration | `wasm-facade.toml`: the targets, and where the types written by hand come from |
| isard's own patterns | `scripts/build/api/`: `keys.ts` (every key an attribute may have, a line each), `patterns.ts` (what the keys mean together), `targets/` (a file per language written) |
| What was read | `scripts/build/api.json`, in git: a change of the API shows in the review |
| What is written | `packages/typescript/src/generated/` and `packages/python/src/isard_map/_map_api.py`, neither in git, never edited |

`bun run api` writes it all again; `bun run build` runs it first. `bun run lint` ends with `wasm-facade check`, which fails
when what is written no longer follows the declarations.

## One option, followed

The option `compressTextures` of a 3D Tiles layer:

1. its field in `crates/domain/layers/src/city/tiles3d/api.rs`, with its documentation and its default;
2. `bun run api`: it is in `generated/city/tiles3d.ts`, in the React component and in Python;
3. how it reaches the engine: most settings name their engine call in the attribute. The options a 3D Tiles layer is
   created with go through a function written by hand, `engineValues` (`packages/typescript/src/city/tiles3d.ts`), then the
   export (`bindings/engine/src/city/tiles3d/bindings.rs`). An option forgotten there is accepted and does nothing: test
   its effect, not only its type.

A generated file looks wrong: find its target in `wasm-facade.toml`, then the pattern in `scripts/build/api/`. A key
the generator does not know stops it, with the place of the declaration. A pattern for a single class costs more than the
lines it saves: write that class by hand.

## Leaving wasm-facade

Nothing at run time depends on it: what it writes is TypeScript and Python as a person would write them. To stop using it:

1. run `bun run api` a last time;
2. take `packages/typescript/src/generated/` and `packages/python/src/isard_map/_map_api.py` out of `.gitignore`, keeping
   `packages/typescript/src/generated/wasm/` there (wasm-bindgen writes that folder, at each build), and commit them;
3. remove `wasm-facade.toml`, `scripts/build/api/`, `scripts/build/api.json`, the package and its calls in `package.json`
   and `scripts/build/build.ts`, and the lint `scripts/lint/generated-folder.ts`;
4. remove the `api.rs` files and the `api(…)` attributes, once their documentation is in the files kept.

From then on, an option is written in each language by hand. The Rust, the engine's exports and the published API do not
change.
