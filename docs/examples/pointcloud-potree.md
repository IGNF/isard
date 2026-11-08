# A Potree point cloud

iTowns' sample lion, a Potree 2.0 octree (`metadata.json`, `hierarchy.bin`, `octree.bin`, its nodes compressed by
Brotli, 4 million points), read by ranges as a COPC file is and decoded in the workers. Not georeferenced: its metres
stood in the Tuileries by a Transverse Mercator of its own (`crs`). See [Potree](../layers/pointclouds#potree).

<LiveExample slug="pointcloud-potree" react height="520px" />

<ExampleCalls slug="pointcloud-potree" />

::: code-group

<<< @/../examples/pointcloud-potree/main.ts [TypeScript]

<<< @/../examples/react/pointcloud-potree/main.tsx [React]

<<< @/../examples/python/pointcloud-potree.py [Python]

<<< @/../examples/react-native/pointcloud-potree/main.tsx [React Native]

<<< @/../examples/element/pointcloud-potree/index.html [Web component]

<<< @/../examples/element/pointcloud-potree/main.ts [Web component (script)]

:::
