# Effects over the frame

The application's own passes in WGSL over the whole frame, once it is drawn (`map.addEffect`), one after the other in
their order: Paris from OpenFreeMap's Liberty style as geometry, its buildings outlined where the scene's depth jumps
(an effect reading the depth: `distance_at`), then a warm grading of the colors. Each is switched on or off. Through
WebGPU and the WebGL2 fallback. See [Effects over the frame](../layers/custom#effects-over-the-frame).

<LiveExample slug="effects" react height="520px" />

<ExampleCalls slug="effects" />

::: code-group

<<< @/../examples/effects/main.ts [TypeScript]

<<< @/../examples/react/effects/main.tsx [React]

<<< @/../examples/python/effects.py [Python]

<<< @/../examples/react-native/effects/main.tsx [React Native]

<<< @/../examples/element/effects/index.html [Web component]

<<< @/../examples/element/effects/main.ts [Web component (script)]

:::
