# Immersive views

Paris in 3D in a headset (`map.enterXR('immersive-vr')`), standing on the parvis of Notre-Dame, the city round you at
1:1, or laid on a table at 1:2000 through a phone's or a headset's cameras (`'immersive-ar'`). A session draws through
the WebGL2 fallback: the map is made with `renderer: 'webgl2'`. The buttons show where the browser offers WebXR
(`GeoMap.xrSupported`). See [Immersive views](../guide/xr).

<LiveExample slug="xr" react height="520px" />

<ExampleCalls slug="xr" />

::: code-group

<<< @/../examples/xr/main.ts [TypeScript]

<<< @/../examples/react/xr/main.tsx [React]

<<< @/../examples/element/xr/index.html [Web component]

<<< @/../examples/element/xr/main.ts [Web component (script)]

<<< @/../examples/shared/xr.ts [Shared]

:::

No Python nor React Native version: a session starts from a click in the page, which neither a notebook's widget nor
an app's web view gives WebXR.
