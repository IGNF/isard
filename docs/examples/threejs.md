# three.js in the map

A custom layer renders a three.js scene with its WebGPU renderer on the map's `GPUDevice`, in the `'3d'` mode: the BD TOPO buildings hide
the cubes circling between them, and the objects hide the buildings. The scene is laid out in metres around an
anchor; `frame.matrixAt(anchor)` is its camera's matrix, exact at any zoom. See [custom layers](../layers/custom).

<LiveExample slug="threejs" react height="520px" />

<ExampleCalls slug="threejs" />

TypeScript and React only: three.js draws in the map's frame from the page, which the [notebook widget](../python/) cannot drive from Python.

::: code-group

<<< @/../examples/threejs/main.ts [TypeScript]

<<< @/../examples/react/threejs/main.tsx [React]

<<< @/../examples/element/threejs/index.html [Web component]

<<< @/../examples/element/threejs/main.ts [Web component (script)]

:::
