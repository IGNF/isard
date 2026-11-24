# wasm-facade

A public API declared once in Rust, written as its bindings: an idiomatic TypeScript facade over the crate's
wasm-bindgen exports, React hooks, a Markdown reference, and any binding a plugin adds. Two parts: the extractor
(the `wasm-facade` crate, `crates/wasm-facade`: Rust read with `syn`, nothing compiled) writes the API as JSON
(`crates/wasm-facade/data/api.schema.json`, versioned); this package reads it and runs the targets.

```sh
wasm-facade generate   # from any folder of the repository: the API extracted, every enabled target written
wasm-facade check      # the same compared: exits 1 on any difference (the lint, the CI)
```

## What a repository does

1. **Declare** in Rust, on the items of the public API, an inert attribute:
   `#[cfg_attr(wasm_facade, api(…))]`. `wasm_facade` is a cfg never set, so the attribute costs nothing (no proc-macro, no
   build time, no dependency) and the crate stays as it is. Tell rustc the cfg exists:
   `[lints.rust] unexpected_cfgs = { level = "warn", check-cfg = ["cfg(wasm_facade)"] }`.
2. **Put an `wasm-facade.toml`** at the repository's root (an empty one works: every key has a default) and list the
   targets it wants.
3. **Register its converters**, if any: a TypeScript module (`converters = "src/converters.ts"`) whose named exports
   take what the facade's user gives and return what the wasm module takes. A declaration names one by its name.
4. **Run `wasm-facade generate`** after a change of the declarations, and `wasm-facade check` in its lint.

The declarations live anywhere in the workspace's members (all of them are read, or `[extract] members`): moving
code between crates or folders changes nothing generated.

## The declarations (the generic patterns)

| Rust | Attribute | TypeScript |
| --- | --- | --- |
| `#[wasm_bindgen] enum Edge { Clamp, Wrap }` | `api(union)` | `type Edge = 'clamp' \| 'wrap'`, mapped to the wasm enum |
| `struct BlurOptions { radius: f64 }` | `api(options)`, fields `api(default = "2")` | `interface BlurOptions`, `BlurOptionsInit`, `defaultBlurOptions` |
| `#[wasm_bindgen] pub fn histogram(…)` | `api(function)` | `histogram(…)` |
| `#[wasm_bindgen] impl Blur { … }` | `api(class, options = "BlurOptions")` | `class Blur`: `new Blur({ radius })`, its methods, `free()` |
| `#[wasm_bindgen(getter)]` / `(setter)` | — | `get radius()` / `set radius(v)` |
| `pub async fn` | — | a method returning `Promise<…>` |
| a `js_sys::Function` parameter | `api(callback = "(row: number) => boolean")` | that parameter typed so |
| a method taking the listener | `api(event = "progress", payload = "number")` | `on('progress', listener)`, returning what stops it |
| a parameter given through a converter | `api(convert = "image=pixels")` | its type the converter's parameter's |
| a result through a converter | `api(result = "toImage")` | its type the converter's result's |

Names: Rust's `snake_case` becomes `camelCase`; a method's or a function's TypeScript name is its `js_name`. A
class's documentation is its `impl` block's doc comment. Types: numbers, `bool`, `String`, slices and `Vec`s of
numbers (typed arrays), `Option`, `Result<_, JsValue>`, the declared enums, and the project's own in `[types]`.

## wasm-facade.toml

See `src/config.ts` for every key. A conventional repository:

```toml
wasm = "../pkg/my_crate.js"      # the wasm-bindgen module, as the facade imports it
converters = "src/converters.ts"

[targets.typescript]             # out = "src/api.ts"
[targets.react]                  # out = "src/hooks.ts", facade = "src/api.ts"
[targets.reference]              # out = "docs/api.md", title = "API"
```

`extractor` (default `["wasm-facade"]`) runs the crate's binary; `[extract]` configures it (`cfg`, `attribute`,
`exported` classes whose methods declarations name with `call_keys`, `members`, `out`); `[format]` formats each
output by extension; `[types]` maps the project's Rust types.

## Plugins

A target is a module whose default export is a `Target` (`src/target.ts`): `outputs(context)` returns whole files or
regions of a file (the lines between `// <api:name>` and `// </api:name>`, `#` in Python), and an optional
`command` runs once they are written. It reads the API through the patterns (`import { classes } from 'wasm-facade'`) or
its own; no target imports another. Enable it with `[targets.<name>] plugin = "path/to/target.ts"`, disable any
target with `enabled = false`.

`test/example-repo` is a repository of its own using wasm-facade (image filters): its declarations
(`filters/src/lib.rs`), its `wasm-facade.toml`, and what wasm-facade writes from them (`src/api.ts`, `src/hooks.ts`,
`docs/api.md`).
