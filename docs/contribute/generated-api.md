# The API generated from Rust

An option of a layer is declared once, in Rust. [wasm-facade](https://github.com/IGNF/wasm-facade), IGN's generator, reads
the declaration and writes what each language shows of it: the TypeScript classes, the React components, the web
component's attributes, the Python methods, the reference. This page says where each piece is, how to follow one option,
and what to do if the tool is given up.

## Where things are

| | Where |
|---|---|
| The declarations | the `api.rs` files of `crates/` and `bindings/`: structs, enums and `impl` blocks with `api(…)` attributes. They are read, never compiled (`#[cfg(isard_api)]`). A layer's style is declared on the struct the engine reads, compiled (`city/tiles3d/style.rs`, `lidar/style.rs`) |
| The generator | the npm package `wasm-facade`, its version fixed in `package.json`: it reads the Rust, checks it, runs the targets |
| Its configuration | `wasm-facade.toml`: the targets, and where the types written by hand come from |
| isard's own patterns | `scripts/build/api/`: `keys.ts` (every key an attribute may have, a line each), `patterns.ts` (what the keys mean together), `targets/` (a file per language written) |
| What was read | `scripts/build/api.json`, in git: a change of the API shows in the review |
| What is written | `packages/typescript/src/generated/` and `packages/python/src/isard_map/_map_api.py`, neither in git, never edited |

`bun run api` writes it all again; `bun run build` runs it first. `bun run lint` ends with `wasm-facade check`, which fails
when what is written no longer follows the declarations.

## One option, followed

The option `pointSize` of a 3D Tiles layer's style, which `setStyle` changes after the creation:

1. its field in `Tiles3dStyle` (`crates/domain/layers/src/city/tiles3d/style.rs`), with its documentation, its default
   for the page (`api(default = "…")`, none here) and for an application (`impl Default`), and the number drawn from it
   (`Tiles3dStyle::drawn`, in the same file);
2. what draws it: the field of `TileStyle` and its use in `crates/domain/layers/src/city/tiles3d/layer/draw.rs`, then the
   shader when it needs one;
3. `bun run api`: it is an option of `addTiles3d` and a field of `setStyle` in TypeScript, in the React component and in
   Python.

Nothing else names it: the page gives its style to the engine as one object, read as JSON into the struct, and the layer
hands the numbers whole to what draws them. The point clouds, the networks and the flow layers work the same way. One
exception: the street wind (`addStreetWind`) takes the flow's style with a height of 3 metres by default, so its
`default` is written in `crates/domain/layers/src/fields/api.rs`, where an option added to `FlowStyle` is named once
more.

An option of the creation alone takes another way, as `compressTextures`: its field in
`crates/domain/layers/src/city/tiles3d/api.rs`, then how it reaches the engine. Most settings name their engine call in
the attribute. An option of the creation is marked `#[api(option)]`: the generated class gives it to the engine's export
(`bindings/engine/src/city/tiles3d/bindings.rs`), in the order of the fields. An option without the mark is accepted and
does nothing: test its effect, not only its type. `#[api(option, internal)]` is an option the package alone gives (the
placement `addSplats` makes): it is in no public type.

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
