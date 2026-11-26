---
name: port-check
description: Checks a rendering change on both backends of the wgpu engine — build, `bun run port` on WebGPU and on the WebGL2 fallback, comparison with main's rendering. Use after a change of the engine's drawing, a shader or a texture (legacy/crates/renderers/wgpu), before committing it, or when the user asks to check an example on WebGPU, on the fallback, or to compare with main (« comparer à main »).
---

# Checking a rendering on WebGPU and on the WebGL2 fallback

> **WebGL2 is being removed (decided 26/11/2026): on the web, isard is WebGPU only.** New work targets WebGPU; the WebGL2 steps below stay only until the removal lands, then go.

The engine (`legacy/crates/renderers/wgpu`, issue #146, merged by PR #147) is built twice: `isard_webgpu` and
`isard_webgl2` (feature `webgl`). WebGPU is the main target; a limit of the WebGL2 fallback alone is acceptable if
it is noted. `legacy/crates/renderers/wgpu/README.md` is authoritative (where things are, pitfalls met): reread "Pitfalls
met" before starting.

## 1. Building

```sh
bun run build      # isard_webgpu, isard_webgl2 and the rest; read the whole size table
```

The build fails on a WGSL error only if naga sees it; the others arrive as GPU errors in the console,
which `bun run port` reports. wgpu-hal's errors on GL (`log::error!`) do **not** reach the console: a
black or empty rendering on the fallback without any error is the sign of a silent GL pitfall.

## 2. Running the touched examples

```sh
bun run port <examples>                       # WebGPU then the WebGL2 fallback (WebGPU hidden from the page)
bun run port <ex> --renderer=webgl2           # one rendering only
bun run port <ex> --camera='{"zoom":15,"pitch":60}'   # the view where the change shows (map.setCamera)
bun run port <ex> --query='?…' --size=640x400 # as a visual test (same size as the baselines)
bun run port <ex> --wait=15000                # plus de temps de chargement (photomaillages, panoramas)
```

The React Native versions (`react-native/<ex>`) load isard from jsDelivr: `port` serves them the local build,
like the visual tests; the capture is then named `port-react-native-<ex>-<renderer>.png`. Their map is in an
iframe: `--camera` does not set the view there.

`--camera` is evaluated as is after `setCamera(`: one more call on the map can be slipped in
(`--camera='{}); window.__isardMaps[0].setSun({azimuth:250,altitude:15}'`) to set a state without touching
the example.

Linux: `CHROME_PATH=…`, `--angle=vulkan` for the GPU in headless, `https_proxy` behind the IGN proxy. The captures
`port-<example>-<renderer>.png` are written to the current folder: run from the scratchpad, and **look** at them
with Read, not only at the output. A side-by-side image (WebGPU | WebGL2) compares better.

For each example and each renderer, note:
- the page's errors and the WebGL warnings (`INVALID_OPERATION…`);
- what the capture shows: the visible change, nothing broken around it (labels, relief, shadows, night).

Choose the examples that exercise the change, plus `basic relief globe` as safeguards. A rendering is also checked
in motion and at night when it has a night rendering (`vector-night`).

## 3. Comparing with main

The reference is main's rendering:
- **visual baseline** when the example has one: `tests/visual/baseline/<example>.png` (640×400, WebGL2 fallback
  under SwiftShader, recorded data), hence `--size=640x400` and the same query; real data may
  differ from the fixtures, compare only what the change draws;
- otherwise **main built separately**, in the scratchpad:
  `git worktree add <scratchpad>/main-wt main`, `bun install` in it,
  `CARGO_TARGET_DIR=<scratchpad>/target-main bun run build` (a `target-main` in the repo is indexed by the IDE),
  copy `scripts/test/port.ts` into its `scripts/`, then the same capture at the same camera; delete afterwards
  (`git worktree remove --force …`).

Measure the gap with pixelmatch (in the devDependencies) rather than by eye, and give it in % of pixels in the
commit message ("as main's (0.02 % of the pixels apart)"). A gap that remains: understand it (precision, draw
order, intended difference) before accepting it.

`bun run test:visual` tests only the WebGL2 fallback (no WebGPU under SwiftShader): run it too on the
touched examples. A result that alternates between two stable values from one run to the next is a state that depends on
arrival order (relief, tiles, asynchronous readbacks), not noise: look for its cause before regenerating.
A baseline regenerated on a Mac can differ from the IGNF runners' one (vector-3d: 0.51 %); the CI's images
are retrieved with `gh run download <id> --repo IGNF/isard -n visual-diffs-<n>`.

## 4. WebGL2 fallback pitfalls already met

- wgpu-hal guesses a texture's GL type at its creation from its layers: one layer → 2D, six square layers →
  cube map; a `D2Array` view on it reads black. Always `render::array_layers(n)`.
- No comparison sampler on a depth array: compare by hand in color layers.
- Two `@group(0) @binding(0)` in the same WGSL module: refused, split the modules.
- Custom layers (`addCustomLayer`) are not drawn on the fallback, by choice.

## 5. Performance

A drawing change is measured (`bun run profile <ex>`, `PROFILE=1 bun run build` for the GPU times per part):
see the skill `perf-measure`.

## 6. Report and commit

Give a table example × renderer (errors, gap to main) and the useful captures. A new wgpu/WGSL/naga pitfall goes
as one line in "Pitfalls met" of `legacy/crates/renderers/wgpu/README.md`. The commit message says what and how, the
examples checked and the gap to main. Never a mention of Claude or AI (no Co-Authored-By).
