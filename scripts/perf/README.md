# Performance

Measures, not tests: their numbers depend on the machine and the network. Run them before and after a change, on the
same machine, against `main`.

| Script | Command | What it measures |
| --- | --- | --- |
| `perf.ts` | `bun run perf [examples]`, `perf moves`, `perf features`, `perf phone` | the heavy examples dragged: fps, frame p95 and max, long tasks, heap, draw calls and main thread a frame, frames drawn left alone |
| `profile.ts` | `bun run profile [examples] [--url=…]` | per phase of a camera move: fps, WebGL calls, the engine's CPU and GPU time a frame, the GPU's costliest parts |
| `bench.ts`, `bench-server.ts` | `bun run bench <scene>` (`bun run build:bench` first) | the benchmark's 3D scenes, isard against iTowns and others, a Markdown table |
| `perf-phone.ts` | `bun run perf phone` | an iPhone's memory over Paris against iOS's limit |
| `feature-colors.ts` | `bun run feature-colors` | a thematic map of 3D Tiles never drawn without its colors (fails past a tolerance) |

Reading the output: each script's header shows a line of its output and what each number is (`perf.ts`,
`profile.ts` in detail).
