# A shader layer

The page's geometry drawn with its own WGSL among the layers (`map.addShaderLayer`), through the map's pipelines, so on
WebGPU and on the WebGL2 fallback alike: one hexagonal prism instanced at 576 columns over the centre of Paris (its
corners a vertex, the columns' centres and heights an instance), lit and colored by its height in the shader. Solid, so
it casts its shadows in the sun; picked as its column, which the pointer lights. See [Shader layers](../layers/shader).

<LiveExample slug="shader-layer" react height="520px" />

<ExampleCalls slug="shader-layer" />

::: code-group

<<< @/../examples/shader-layer/main.ts [TypeScript]

<<< @/../examples/react/shader-layer/main.tsx [React]

<<< @/../examples/python/shader-layer.py [Python]

<<< @/../examples/react-native/shader-layer/main.tsx [React Native]

<<< @/../examples/element/shader-layer/index.html [Web component]

<<< @/../examples/element/shader-layer/main.ts [Web component (script)]

<<< @/../examples/shared/shader-layer.ts [Shared]

:::
