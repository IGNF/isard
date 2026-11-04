# Performance report

Where a map spends its time: `map.report({ seconds })` records it for a few seconds as the camera turns, then reads
its layers. Its frames (their intervals, the engine's time on the main thread, those drawn while nothing changed), the
GPU's time by layer (WebGPU, the last third of the recording), the main thread's long tasks, the requests of the page
and of its workers by server, the layers' counters and GPU memory, what holds the map back (the GPU, the main thread, the network or something
else), and the causes of slowness found, each with what
to do about it: a WMS to serve as WMTS, 3D Tiles without coarse levels of detail, frames asked for in a loop, a slow
server… The panel shows a report after another over the Lille photomesh; `JSON.stringify(report)` gives it whole,
for an issue. See [Performance](../guide/performance#a-report-of-a-running-map).

<LiveExample slug="perf-report" react height="560px" />

<ExampleCalls slug="perf-report" />

::: code-group

<<< @/../examples/perf-report/main.ts [TypeScript]

<<< @/../examples/react/perf-report/main.tsx [React]

<<< @/../examples/python/perf-report.py [Python]

<<< @/../examples/react-native/perf-report/main.tsx [React Native]

<<< @/../examples/shared/perf-report.ts [shared/perf-report.ts]

<<< @/../examples/element/perf-report/index.html [Web component]

<<< @/../examples/element/perf-report/main.ts [Web component (script)]

:::
