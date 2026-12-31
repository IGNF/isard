---
name: perf-measure
description: Measures isard's performance before/after a change — frames, main-thread CPU, GPU time per part, long tasks, memory, loading, image in full motion — with `bun run perf` and `bun run profile`, against main. Use after any change of the drawing, the workers or the data path, before saying a feature is finished, or when the user talks about fps, slowness (« lenteur »), stutters (« saccades »), memory (« mémoire ») or a profile (« profil »).
---

# Measuring isard's performance

Performance is essential: it is what isard sells against iTowns and MapLibre. A rendering feature
is not finished until it is measured against the existing path.

## 1. A reference

Measure the same thing on main (or the previous commit) and on the branch, on the same machine, the same network, one
after the other. Main separately: `git worktree add ../isard-main main`, `bun install && bun run build` in it, then the same
commands; `git worktree remove ../isard-main` afterwards. Numbers vary from one run to the next: run twice,
and conclude only on a gap larger than that noise.

### One measurement at a time on the machine

Two measurements at the same time, or a measurement during a build (your own, another agent's, another session's),
skew each other: the numbers are worthless. It happened with two agents in parallel on #526. Every measurement goes through
a shared lock, `/tmp/isard-perf.lock`. The scripts of `scripts/perf/` take it themselves and wait for it (never make it
before running one: it would wait for you). A measurement they do not make (`cargo bench`, a first image by hand) takes it by
hand, its pid inside (a lock without one is taken over after a minute), and checks that no build is running:

```sh
L=/tmp/isard-perf.lock
until mkdir $L 2>/dev/null; do sleep 15; done; echo $$ > $L/pid
pgrep -fl "rustc |wasm-opt|scripts/build/build.ts|vitepress build|scripts/perf/perf.ts|scripts/perf/profile.ts|cargo bench" | grep -v pgrep && echo "busy: wait"
<the measurement>
rm -r $L
```

Hold the lock around each run, never across a batch that waits for builds between runs (an agent once held it four
hours that way, every other measurement waiting), and release it when a run fails (`trap 'rm -r $L' EXIT`).

A measurement during which a build or another measurement started (watch for it during the run) is thrown away and
redone. A measurement taken while another program loads the machine is "under load": redo it on a quiet machine.

## 2. The tools

```sh
bun run build                       # first
bun run perf                        # 3D vector examples day/night and winds: drag, frames, long tasks, heap,
                                    # draw calls; then a still map (must drop to 0 frames)
bun run perf <examples> --headed    # in a window, the real GPU
bun run perf --report               # a map.report() during the drag: its cost, its last third, its diagnosis
bun run perf moves                  # the benchmark's moves (#138), isard then MapLibre (`bun run build:bench`)
bun run profile <examples>          # per phase (pan, zoom, rotation, tilt): fps, draw calls, CPU and GPU / frame
PROFILE=1 bun run build             # for the GPU time per part (backdrop, ground, each layer, shadows)
bun run profile <ex> --parts        # these parts phase by phase
bun run profile <ex> --before='map.setSun(undefined)'   # what a part costs
bun run profile --url=http://…      # an application served elsewhere (geo-reach, geo-flood)
```

Linux: `--angle=vulkan` (headless on the GPU), `CHROME_PATH`, `https_proxy`. Headless Chromium on the Intel GPU:
`--use-angle=gl-egl --enable-gpu --ignore-gpu-blocklist`.

Read the profile to know where the limit is: many draws and state changes, milliseconds of CPU
→ limited by the CPU and the API; high GPU time per frame → limited by the GPU.

## 3. What the scripts do not show

- **Image in full motion**: a capture during a long move (stale tiles, holes, labels that
  flicker); look at it.
- **Loading**: time to the first complete image, and wasm memory + JS heap after loading.
- **Named wasm functions** in a CPU profile: rebuild the core with `wasm-opt -O3 -g` (without
  `--strip-debug`), swap it into `examples/dist/` for the measurement, then a normal rebuild. Or
  `PROFILE=1 bun run build`, which keeps the names.
- **Main thread held by uploads**: a `queue.write_buffer` of several MB goes through the GPU process's transfer
  buffer (`CommandBufferProxyImpl::WaitForToken` in a trace); prefer `create_buffer_init`.
- **CPU clock on Apple Silicon**: a branch that removes background work can read more main-thread ms/frame for identical code; `perf:main` holds the clock with a constant one-core load; check with the same load on both sides or by comparing the compiled wasm.

## 4. Report

A before / after table per example and per phase: fps and frame interval (median, p95, worst), CPU / frame,
GPU / frame (and the part that moves), draw calls, long tasks, heap and wasm memory, frames at rest. State the
machine and the browser. A regression: understand it and fix it, or write it in the PR
with its reason. Module sizes stay within their budgets (`scripts/build/modules.ts`).
