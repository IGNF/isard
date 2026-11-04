# Swipe on a mesh

Two states of Strasbourg around the cathedral in 3D: the photomeshes of the Eurométropole (open data, 3D Tiles) of 2018
left of the line and of 2022 right of it, alone: no relief nor imagery to load under them, the camera settles on the
meshes. The 2022 mesh is the swipe's `other`: each mesh shows on
its side only, never drawn over the other. The 2018 mesh is ContextCapture's, its tiles in the `CESIUM_RTC` extension.
Drag the line, turn and tilt the map.

<LiveExample slug="swipe-mesh" react height="520px" />

<ExampleCalls slug="swipe-mesh" />

In React, the 2022 mesh is in a `<SwipeOther>`.

::: code-group

<<< @/../examples/swipe-mesh/main.ts [TypeScript]

<<< @/../examples/react/swipe-mesh/main.tsx [React]

<<< @/../examples/python/swipe-mesh.py [Python]

<<< @/../examples/react-native/swipe-mesh/main.tsx [React Native]

<<< @/../examples/element/swipe-mesh/index.html [Web component]

<<< @/../examples/element/swipe-mesh/main.ts [Web component (script)]

:::
