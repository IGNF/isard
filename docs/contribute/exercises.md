# Exercises

Katas in the repository itself: each names the files to open and the command that says when it is done. Some are
exercises, to learn a part and then throw away; the others are real gaps of isard, whose pull request is merged.

The katas kept have their issue, labelled `kata` ([the list](https://github.com/IGNF/isard/issues?q=label%3Akata)).
Some start from a branch of their own, one commit on `main`: the failing tests to make pass (1, 2, 5, 6) or the test
to write (3). Branch off it, and open the pull request with the `kata` label, linked to the issue:

```sh
git fetch origin && git switch -c trigonometry origin/kata/trigonometry
# … make the tests pass …
gh pr create --fill --label kata --body "Closes #461"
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

The katas with an issue are real gaps of isard: their pull request is merged (10's if it gains). The others (3, 4, 7,
8) are exercises, thrown away once done.

## 1. Trigonometry in styles

MapLibre styles may use `sin`, `cos`, `tan`, `asin`, `acos` and `atan`; isard warns that they are not supported and
gives no value: a filter drops the feature, a property takes its default.

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`, the math operators beside `sqrt` and `ln`) and
  `packages/typescript/test/style/vectorstyle.test.ts` ("arithmetic").
- Start from `kata/trigonometry`: its tests, from the [MapLibre style
  specification](https://maplibre.org/maplibre-style-spec/expressions/#math), fail. Make them pass.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

## 2. `to-rgba` in styles

`["to-rgba", color]` gives a color's `[r, g, b, a]`, the channels from 0 to 255 and the alpha from 0 to 1. Beside
`to-color` in the same file. Start from `kata/to-rgba`, its test failing.

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`) and `packages/typescript/test/style/vectorstyle.test.ts`.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

## 3. A geodesy test in Rust

`crates/geodesy/src/body.rs` turns longitudes, latitudes and heights into Earth-centred coordinates and back, and
gives the east, north and up directions at a point (`enu`). Read it and its tests (its `mod tests`, at the end of the
file), then add one: the three directions are unit vectors at right angles, at the poles and on the antimeridian as
anywhere else. Start from
`kata/geodesy-test`: the test is there, to write.

- Done: `cargo test -p isard-geodesy body`, `cargo clippy -p isard-geodesy --all-targets`.
- Learns: the crate's layout, `glam`'s `DVec3`, the tests beside the code, the workspace's lints.

## 4. One example changed in one version

Change the zoom of `examples/basic/main.ts` only, build, and run `bun run test:visual basic`. Read what fails and why
(`basic.python`, `basic.react-native`, `basic.element`), then bring the four other versions in step
(`examples/react/basic`, `examples/python/basic.py`, `examples/react-native/basic`, `examples/element/basic`) and
update the picture ([Visual tests](./visual-tests#updating-a-picture)). Thrown away at the end.

## 5. `slice` and `index-of` in styles

`["slice", input, start, end?]` and `["index-of", needle, haystack, from?]`, on strings and arrays, as the
specification says. Start from `kata/slice-index-of`, its tests failing, the edge cases included (negative indices,
a missing needle).

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`) and `packages/typescript/test/style/vectorstyle.test.ts`.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

## 6. `let` and `var` in styles

`["let", name, value, …, body]` binds names that `["var", name]` reads inside its body. The evaluator's context
(`Context`) has no variables yet: decide where they live, so that a nested `let` hides an outer one and nothing leaks
out of its body. The design is reviewed before the code, in the issue. Start from `kata/let-var`, its tests failing.

- Open `packages/typescript/src/style/vectorstyle.ts` (`evaluate`) and `packages/typescript/test/style/vectorstyle.test.ts`.
- Done: `bun test packages/typescript/test/style/vectorstyle.test.ts`, then a pull request.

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

## 8. A shader changed, seen on both renderers

In `crates/core/src/draw/shaders/layers/features/circles.wgsl`, draw the circles as squares, or tint them by their
position on the screen. Build, then `bun run port mgrs` (an example drawing circles): the change drawn through WebGPU,
then through the WebGL2 fallback (`port-*.png` at the root). Find where the Rust side sets the shader's inputs
(the scene's circle layer, `crates/scene/src/data/circles.rs`: its uniforms, drawn by wgpu and Metal alike). Thrown
away at the end.

Each change of a shader costs a build (`bun run build`: a few minutes once the caches are warm), and `port` needs a
Google Chrome or Chromium installed ([Setup](./setup)): change several things between two builds.

## 9. Blurred circles (`blur`)

A feature from end to end, as any feature of isard: circles faded at their edge over a share of their radius, the
`blur` option of `addCircles` and MapLibre's `circle-blur` in the vector basemaps.

1. The issue: the option, its unit, its default, how it meets the stroke.
2. The API: `CircleStyle` in `packages/typescript/src/data/features.ts`, turned into the engine's numbers.
3. The engine: the scene's circle layer (`crates/scene/src/data/circles.rs`, its uniforms), its shader
   (`crates/core/src/draw/shaders/layers/features/circles.wgsl`) and the page API's side in wgpu
   (`crates/renderers/wgpu/src/render/layers/features/circles.rs`), checked with `bun run port`.
4. The vector basemaps: `circle-blur` read by the basemap worker (`packages/typescript/src/decoding/basemap/geometry.ts`,
   `packages/typescript/src/cartography/worker/raster.ts`), beside `circle-radius`.
5. The example in its five versions, its picture, the docs page (`docs/layers/features.md`), `docs/api.md`, the
   changelog.
6. Its cost measured, the checks, the pull request, the review.

## 10. A frame made cheaper

`bun run profile <example>` shows where a frame's time goes, on the CPU and the GPU. Pick an example, find the most
expensive part of its frames, and make it cheaper. Done when `bun run perf` says so against `main` on the same machine,
the pictures unchanged ([Performance](../guide/performance)). A measured failure is a result too: it is written down
in an issue.
