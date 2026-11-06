# Models along paths

Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h and Cesium's walkers going round the Arc de
Triomphe: each moves along its path at the map's time (`ModelInstance.path`), turned along it, its animation played
with the clock (`animation`: the trucks' wheels turning as fast as they go, the walkers' steps), the clock running its
loop again and again (`play`). Click a truck: the camera follows it (`position`, at each `'time'` event). Over a 3D
vector map: OpenFreeMap's Liberty style drawn as geometry (`vectorTiles`, `vectors`), its buildings raised with roofs
from their outlines (the arch among them), its trees, lamps and street names. See [Along
paths](../layers/models#along-paths), [Animations](../layers/models#animations) and [Time](../guide/time).

<LiveExample slug="model-paths" react height="520px" />

<ExampleCalls slug="model-paths" />

::: code-group

<<< @/../examples/model-paths/main.ts [TypeScript]

<<< @/../examples/react/model-paths/main.tsx [React]

<<< @/../examples/python/model-paths.py [Python]

<<< @/../examples/react-native/model-paths/main.tsx [React Native]

<<< @/../examples/element/model-paths/index.html [Web component]

<<< @/../examples/element/model-paths/main.ts [Web component (script)]

<<< @/../examples/shared/model-paths.ts [The paths]

:::
