# Exercises

Katas in the repository itself: each names the files to open and the command that says when it is done, and
ends with hints, folded, from where to start to the way through: open them one at a time when stuck. Katas are
exercises: their branches and pull requests are never merged into `main`, so that each kata stays the same for the
next person who does it.

The katas kept have their issue, labelled `kata` ([the list](https://github.com/IGNF/isard/issues?q=label%3Akata)).
Some start from a branch of their own, one commit on `main`: the failing tests to make pass (1, 2, 5, 6) or the test
to write (3). Branch off it; to have your work reviewed, open a pull request with the `kata` label, linked to the
issue, and close it once reviewed:

```sh
git fetch origin && git switch -c trigonometry origin/kata/trigonometry
# … make the tests pass …
gh pr create --fill --label kata --body "Kata #461, not to merge"
```

| | Kata | Difficulty | Time | Issue | Done when | Learns |
|---|---|---|---|---|---|---|
| 1 | Trigonometry in styles | easy | 1–2 h | [#461](https://github.com/IGNF/isard/issues/461) | `bun test` on `vectorstyle.test.ts` | the style expressions, the package's tests |
| 2 | `to-rgba` in styles | easy | 1–2 h | [#462](https://github.com/IGNF/isard/issues/462) | `bun test` on `vectorstyle.test.ts` | the same, colors |
| 3 | A geodesy test in Rust | easy | 1–2 h | — | `cargo test` | reading Rust, `crates/geodesy` |
| 4 | One example changed in one version | easy | 1–2 h | — | `bun run test:visual` | the five versions, the visual tests |
| 5 | `slice` and `index-of` in styles | medium | 1–2 h | [#463](https://github.com/IGNF/isard/issues/463) | `bun test` on `vectorstyle.test.ts` | the expressions, their types |
| 6 | `let` and `var` in styles | hard | 2 h, the design first | [#464](https://github.com/IGNF/isard/issues/464) | `bun test` on `vectorstyle.test.ts`, the design reviewed | an evaluator's scope |
| 7 | A raster tile followed through the code | medium | half a day | — | answers with `file:line` | the whole path, TypeScript to GPU |
| 8 | A shader changed, seen on both renderers | medium | half a day | — | `bun run port` | the engine, WGSL, WebGPU and WebGL2 |
| 9 | Blurred circles (`blur`) | hard | a day | [#465](https://github.com/IGNF/isard/issues/465) | the checks, a review | a feature from end to end |
| 10 | A frame made cheaper | hard | a day, open | [#466](https://github.com/IGNF/isard/issues/466) | `bun run perf` against `main` | measuring, profiling |

The katas with an issue name a real gap of isard: the kata is the exercise, and the gap itself is closed later by an
ordinary pull request, not by a kata's branch. The others (3, 4, 7, 8) are exercises only, thrown away once done.

## 1. Trigonometry in styles

MapLibre styles may use `sin`, `cos`, `tan`, `asin`, `acos` and `atan`; isard warns that they are not supported and
gives no value: a filter drops the feature, a property takes its default.

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`, the math operators beside `sqrt` and `ln`) and
  `packages/typescript/test/style/vectorstyle.test.ts` ("arithmetic").
- Start from `kata/trigonometry`: its tests, from the [MapLibre style
  specification](https://maplibre.org/maplibre-style-spec/expressions/#math), fail. Make them pass.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: where to start
Run only this file's tests while you work, they take a second:

```sh
bun test packages/typescript/test/style/vectorstyle.test.ts
```

Read the failing test first: it says exactly what is expected, value by value.
:::

::: details Hint 2: the two places
An operator lives in two places of `vectorstyle.ts`: in the `OPERATORS` set (an array starting with a name
outside it is a literal array, not an expression: `isExpression` is false) and as a `case` of the `switch` in
`evaluate`. Forget the first and some tests pass while `isExpression` fails.
:::

::: details Hint 3: the shape of the code
Look at `case 'sqrt':` and `case 'ln':` near the end of `evaluate`: one argument,
evaluated as a number by `num(0)`. The trigonometric functions are the same, with `Math.sin`, `Math.cos`… In radians,
as MapLibre: no conversion. `Math.asin(2)` is `NaN`, and the test expects exactly that.
:::

## 2. `to-rgba` in styles

`["to-rgba", color]` gives a color's `[r, g, b, a]`, the channels from 0 to 255 and the alpha from 0 to 1. Beside
`to-color` in the same file. Start from `kata/to-rgba`, its test failing.

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`) and `packages/typescript/test/style/vectorstyle.test.ts`.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: where to start
Run only this file's tests while you work, they take a second:

```sh
bun test packages/typescript/test/style/vectorstyle.test.ts
```

Read the failing test first: it says exactly what is expected, value by value.
:::

::: details Hint 2: the two places
An operator lives in two places of `vectorstyle.ts`: in the `OPERATORS` set (an array starting with a name
outside it is a literal array, not an expression: `isExpression` is false) and as a `case` of the `switch` in
`evaluate`. Forget the first and some tests pass while `isExpression` fails.
:::

::: details Hint 3: what is already there
`color(value)` (near the top of `vectorstyle.ts`) turns any color (a CSS string,
an `rgba` result) into `[r, g, b, a]`, each from 0 to 1, or `undefined` when it is not one. `to-rgba` wants the
channels from 0 to 255 and the alpha from 0 to 1, and `null` (not `undefined`) for what is not a color.
:::

::: details Hint 4: the way through
```ts
case 'to-rgba': {
  const c = color(ev(0));

  return c ? [c[0] * 255, c[1] * 255, c[2] * 255, c[3]] : null;
}
```
:::

## 3. A geodesy test in Rust

`crates/geodesy/src/body.rs` turns longitudes, latitudes and heights into Earth-centred coordinates and back, and
gives the east, north and up directions at a point (`enu`). Read it and its tests (its `mod tests`, at the end of the
file), then add one: the three directions are unit vectors at right angles, at the poles and on the antimeridian as
anywhere else. Start from
`kata/geodesy-test`: the test is there, to write.

- Done: `cargo test -p isard-geodesy body`, `cargo clippy -p isard-geodesy --all-targets`.
- Learns: the crate's layout, `glam`'s `DVec3`, the tests beside the code, the workspace's lints.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: where to start
`cargo test -p isard-geodesy body` runs the tests of `body.rs` only; the new one panics on
its `todo!`. Read `enu` (just above `mod tests`) and the test beside it, `up_is_the_ellipsoid_normal`: it already
checks one point.
:::

::: details Hint 2: what to check
For each point, with `let [east, north, up] = enu(lon, lat);`:

- each is a unit vector: `(v.length() - 1.0).abs() < 1e-12`;
- they are at right angles: `east.dot(north)`, `east.dot(up)`, `north.dot(up)` near 0;
- right-handed: `(east.cross(north) - up).length() < 1e-12`.
:::

::: details Hint 3: the points
A list of `(lon, lat)` and a `for` over it: the equator at 0°, a city (Lille, 3.06, 50.63),
both poles (lat ±90), both sides of the antimeridian (179.9 and -179.9), a negative longitude. Then swap two lines of
`enu` and see which assertion fails and why: that is the point of the test.
:::

## 4. One example changed in one version

Change the zoom of `examples/basic/main.ts` only, build, and run `bun run test:visual basic`. Read what fails and why
(`basic.python`, `basic.react-native`, `basic.element`), then bring the four other versions in step
(`examples/react/basic`, `examples/python/basic.py`, `examples/react-native/basic`, `examples/element/basic`) and
update the picture ([Visual tests](./visual-tests#updating-a-picture)). Thrown away at the end.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: what fails
`bun run test:visual basic` draws the example in all its versions and compares each with the
same baseline picture. Changing one version only makes the others differ from it: the report (its path is printed)
shows each picture, the baseline and their difference.
:::

::: details Hint 2: bringing them in step
The same zoom in `examples/react/basic`, `examples/python/basic.py`,
`examples/react-native/basic` and `examples/element/basic` (search for the old value). Then
`bun run test:visual basic --update` rewrites the baseline: look at it before committing.
:::

## 5. `slice` and `index-of` in styles

`["slice", input, start, end?]` and `["index-of", needle, haystack, from?]`, on strings and arrays, as the
specification says. Start from `kata/slice-index-of`, its tests failing, the edge cases included (negative indices,
a missing needle).

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`) and `packages/typescript/test/style/vectorstyle.test.ts`.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: where to start
Run only this file's tests while you work, they take a second:

```sh
bun test packages/typescript/test/style/vectorstyle.test.ts
```

Read the failing test first: it says exactly what is expected, value by value.
:::

::: details Hint 2: the two places
An operator lives in two places of `vectorstyle.ts`: in the `OPERATORS` set (an array starting with a name
outside it is a literal array, not an expression: `isExpression` is false) and as a `case` of the `switch` in
`evaluate`. Forget the first and some tests pass while `isExpression` fails.
:::

::: details Hint 3: characters, not code units
A JavaScript string's indices count UTF-16 code units: `'🌊'.length` is 2.
The specification counts characters, and the test has an emoji. `Array.from(text)` splits a string into its
characters; slice that array, then `join('')`.
:::

::: details Hint 4: the way through
`slice`: evaluate the input; a string becomes `Array.from(input)`, an array stays as it is,
anything else gives `null`. `Array.prototype.slice` already handles negative indices and a missing end. Join back a
string's characters.

`index-of`: on an array, `indexOf(needle, from)`; on a string, find it in the characters (compare
`Array.from(haystack)` from `from` on with `Array.from(needle)`), so that the index counts characters too; `-1` when
it is not there or the haystack is neither.
:::

## 6. `let` and `var` in styles

`["let", name, value, …, body]` binds names that `["var", name]` reads inside its body. The evaluator's context
(`Context`) has no variables yet: decide where they live, so that a nested `let` hides an outer one and nothing leaks
out of its body. The design is reviewed before the code, in the issue. Start from `kata/let-var`, its tests failing.

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`) and `packages/typescript/test/style/vectorstyle.test.ts`.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: where to start
Run only this file's tests while you work, they take a second:

```sh
bun test packages/typescript/test/style/vectorstyle.test.ts
```

Read the failing test first: it says exactly what is expected, value by value.

Write the design in the issue first: where the names live, how a nested `let` hides an outer one.
:::

::: details Hint 2: where the names live
`evaluate(e, ctx)` passes its `Context` down to every sub-expression. Give it the names:
an optional `vars` field (a `ReadonlyMap<string, unknown>`). A `let` evaluates its values with the outer context,
then evaluates its body with a new context, `{ ...ctx, vars: new Map([...(ctx.vars ?? []), [name, value]]) }`: the
outer one is untouched, so nothing leaks out of the body.
:::

::: details Hint 3: the two places
An operator lives in two places of `vectorstyle.ts`: in the `OPERATORS` set (an array starting with a name
outside it is a literal array, not an expression: `isExpression` is false) and as a `case` of the `switch` in
`evaluate`. Forget the first and some tests pass while `isExpression` fails.

`var` returns `ctx.vars?.get(name) ?? null`.
:::

::: details Hint 4: the walkers
`usesZoom` and `isFeatureDependent` walk the expression's arrays: a `let` whose value reads
the zoom or the feature already contains `['zoom']` or `['get', …]`, so they find it with no change. Check that the
last two assertions pass before changing them.
:::

## 7. A raster tile followed through the code

From `map.add` of a raster layer in an example to the tile drawn on the screen: write down each step as a `file:line`
and one sentence. The questions to answer on the way:

- Where is it decided which tiles a view needs, and at which level?
- Which thread fetches and decodes the image, and how does it reach the engine?
- Where does the tile wait on the GPU, and what is drawn while it is missing?
- What frees it, and when?

Take `examples/lambert93/main.ts` (`map.addRaster` of a WMTS) as the starting point. Start from
[Architecture](../architecture) and "A layer from end to end" in [Develop and release](../guide/develop).
The answers are compared together; they feed the page on this path.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: the first steps
In TypeScript: `map.addRaster` (`packages/typescript/src/map.ts`) makes a `RasterLayer` and
calls the engine through its bindings (`src/wasm/`). Search for the engine method it calls in
`legacy/crates/renderers/wgpu/src` (its `#[wasm_bindgen(js_name = …)]`).
:::

::: details Hint 2: the tiles chosen
`legacy/crates/core/src/view/tiles.rs` picks the tiles a view needs and their level;
`legacy/crates/engine/src/raster.rs` (`RasterSource`) keeps a source's tiles. `cargo run --release -p isard-tools -- tiles
--zoom 15 --pitch 60` shows the choice for a camera, without a browser.
:::

::: details Hint 3: fetched, kept, drawn, freed
The download and decoding: `legacy/crates/engine/src/raster/fetch.rs` (the host's
`fetch_image`, `createImageBitmap` in a browser). The slots of the pool, least recently used first:
`legacy/crates/core/src/raster/cache.rs`. Drawn: `legacy/crates/scene/src/ground.rs` (the ground's draws), what stands in for a
missing tile: its parent's slot, coarser. Freed: when its slot is reused, and `RasterSource::release`.
:::

## 8. A shader changed, seen on both renderers

In `legacy/crates/core/src/draw/shaders/layers/features/circles.wgsl`, draw the circles as squares, or tint them by their
position on the screen. Build, then `bun run port mgrs` (an example drawing circles): the change drawn through WebGPU,
then through the WebGL2 fallback (`port-*.png` at the root). Find where the Rust side sets the shader's inputs
(the scene's circle layer, `legacy/crates/scene/src/data/circles.rs`: its uniforms, drawn by wgpu and Metal alike). Thrown
away at the end.

Each change of a shader costs a build (`bun run build`: a few minutes once the caches are warm), and `port` needs a
Google Chrome or Chromium installed ([Setup](./setup)): change several things between two builds.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: the fragment
In `circles.wgsl`, `fragment` works out the disc per pixel: `in.offset` is the pixel's
position from the center, `d` its distance, `in.radii` the fill's and the stroke's radii. A square: replace
`length(in.offset)` by `max(abs(in.offset.x), abs(in.offset.y))`.
:::

::: details Hint 2: a tint by position
`@builtin(position)` gives the pixel's position on the screen: add it to the
fragment's input (`CircleOut`) and mix the color with it. Compare what WebGPU and WebGL2 draw: the same WGSL,
translated to GLSL by naga for the fallback.
:::

## 9. Blurred circles (`blur`)

A feature from end to end, as any feature of isard: circles faded at their edge over a share of their radius, the
`blur` option of `addCircles` and MapLibre's `circle-blur` in the vector basemaps.

1. The issue: the option, its unit, its default, how it meets the stroke.
2. The API: `CircleStyle` in `packages/typescript/src/data/features.ts`, turned into the engine's numbers.
3. The engine: the scene's circle layer (`legacy/crates/scene/src/data/circles.rs`, its uniforms), its shader
   (`legacy/crates/core/src/draw/shaders/layers/features/circles.wgsl`) and the page API's side in wgpu
   (`legacy/crates/renderers/wgpu/src/render/layers/features/circles.rs`), checked with `bun run port`.
4. The vector basemaps: `circle-blur` read by the basemap worker (`packages/typescript/src/decoding/basemap/geometry.ts`,
   `packages/typescript/src/cartography/worker/raster.ts`), beside `circle-radius`.
5. The example in its five versions, its picture, the docs page (`docs/layers/features.md`), `docs/api.md`, the
   changelog.
6. Its cost measured, the checks, the pull request, the review.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: the issue first
Read MapLibre's `circle-blur`: a fraction of the radius, 0 by default, 1 blurring from the
center out. Decide in the issue how it meets the stroke before writing code.
:::

::: details Hint 2: the shader
In `circles.wgsl`, the disc's edge is `smoothstep` over `w` (one pixel). A blur widens it:
over `blur × radius` instead of `w`, from the radius inwards. The blur reaches the shader as a per-feature value,
beside the radius and the stroke width.
:::

::: details Hint 3: the path of a style value
Follow `strokeWidth` from `CircleStyle` (`packages/typescript/src/data/features.ts`)
to the scene's circle layer (`legacy/crates/scene/src/data/circles.rs`) and the shader: the blur takes the same path. For the
basemaps, follow `circle-stroke-width` in the two workers named above.
:::

## 10. A frame made cheaper

`bun run profile <example>` shows where a frame's time goes, on the CPU and the GPU. Pick an example, find the most
expensive part of its frames, and make it cheaper. Done when `bun run perf` says so against `main` on the same machine,
the pictures unchanged ([Performance](../guide/performance)). A measured failure is a result too: it is written down
in an issue.

**Stuck?** Open the hints one at a time, the last one gives the way through.

::: details Hint 1: measuring first
`bun run profile <example>` gives each phase's fps, CPU and GPU per frame;
`PROFILE=1 bun run build` then `--parts` gives the GPU time per part (the ground, each layer, the shadows). Measure
twice: only a gap larger than the noise counts. Close other applications.
:::

::: details Hint 2: where the time goes
Many draws and much CPU per frame: the CPU and the API limit it (fewer draws, less
per frame). A high GPU time in one part: its shader or its overdraw. Read [Performance](../guide/performance) for
the tools and what each says.
:::
