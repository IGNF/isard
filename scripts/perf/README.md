# Performance

Measures, not tests: their numbers depend on the machine and the network. Run them before and after a change, on the
same machine, against `main`.

| Script | Command | What it measures |
| --- | --- | --- |
| `perf.ts` | `bun run perf [examples]`, `perf moves`, `perf features`, `perf phone` | the heavy examples dragged: fps, frame p95 and max, long tasks, heap, draw calls and main thread a frame, frames drawn left alone |
| `against-main.ts` | `bun run perf:main [examples] [--runs=2] [--profile] [--headed]` | the checkout against main: main built apart (`$TMPDIR/isard-perf/main`, reused while main has not moved), `perf` (and `profile --parts`) on both, runs alternated, under the machine's lock; a before/after table with a verdict per number, a report for the PR |
| `crates-against-main.ts` | `bun run perf:crates [--base=<commit>] [--runs=3] [--all]` | the crates' benchmarks on main and on the current commit, in turn, and what `isard tiles` and `isard draws` print on both; no frame, no GPU. Run by the Performance workflow on pull requests |
| `profile.ts` | `bun run profile [examples] [--url=…]` | per phase of a camera move: fps, WebGL calls, the engine's CPU and GPU time a frame, the GPU's costliest parts |
| `bench.ts`, `bench-server.ts` | `bun run bench <scene>` (`bun run build:bench` first) | the benchmark's 3D scenes, isard against iTowns and others, a Markdown table |
| `perf-phone.ts` | `bun run perf phone` | an iPhone's memory over Paris against iOS's limit |
| `feature-colors.ts` | `bun run feature-colors` | a thematic map of 3D Tiles never drawn without its colors (fails past a tolerance) |
| `examples.ts`, `gpu-timings.ts` | used by `perf.ts`, `against-main.ts`; `profile.ts` | the examples measured when none is named; the GPU's times, each frame's once |

Against main: `bun run perf:main` is the measure before a merge (docs/contribute/domain.md). It waits for the lock
every script of this folder takes before it measures (`scripts/shared/measure-lock.ts`), refuses while a build runs, and
stops (unless `--force`) while a game runs, a laptop's battery is under 30 % or the load average is over the performance
cores' count: numbers taken on a busy machine are void. A laptop may be measured on a charged battery.
Its table gives main's and the branch's medians, their difference, the noise (the runs' spread, at least a floor per
metric) and the verdict (within noise, not decided, better, WORSE), then `no path slower` or the slower paths, and the report's path
(the Markdown table for the PR, every run's output). `--build-only` builds main in the cache and stops (no quiet
machine needed). The cache's worktree shows in `git worktree list`; removed, it is made again.

Reading the output: each script's header shows a line of its output and what each number is (`perf.ts`,
`profile.ts`, `against-main.ts` in detail).
