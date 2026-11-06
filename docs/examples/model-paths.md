# Models along paths

Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h, the Arc de Triomphe in the middle: each truck
moves along its path at the map's time (`ModelInstance.path`), turned along it, the clock running a lap again and
again (`play`). Click a truck: the camera follows it (`position`, at each `'time'` event). See [Along
paths](../layers/models#along-paths) and [Time](../guide/time).

<LiveExample slug="model-paths" react height="520px" />

<ExampleCalls slug="model-paths" />

::: code-group

<<< @/../examples/model-paths/main.ts [TypeScript]

<<< @/../examples/react/model-paths/main.tsx [React]

<<< @/../examples/python/model-paths.py [Python]

<<< @/../examples/react-native/model-paths/main.tsx [React Native]

<<< @/../examples/element/model-paths/index.html [Web component]

<<< @/../examples/element/model-paths/main.ts [Web component (script)]

<<< @/../examples/shared/model-paths.ts [The trucks' paths]

:::
