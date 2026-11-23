# three.js in the map

`isard/three` draws a three.js scene in the map, in the `'3d'` mode: the BD TOPO buildings hide the cubes circling
between them, and the objects hide the buildings. The scene is laid out in metres around an anchor, its camera the
map's, exact at any zoom; a click names the object under it, the scene's objects picked as the map's features (`map.pickFeature`), a building
before them hiding them. Through three's WebGPU renderer on the
map's device, its WebGL renderer on the WebGL2 fallback. See [custom layers](../layers/custom#three-js).

<LiveExample slug="threejs" height="520px" />

<ExampleCalls slug="threejs" />

TypeScript and React only: three.js draws in the map's frame from the page, which the [notebook widget](../python/) cannot drive from Python.

::: code-group

<<< @/../examples/threejs/main.ts [TypeScript]

<<< @/../examples/react/threejs/main.tsx [React]

<<< @/../examples/element/threejs/index.html [Web component]

<<< @/../examples/element/threejs/main.ts [Web component (script)]

:::
