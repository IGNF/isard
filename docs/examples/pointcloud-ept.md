# An EPT point cloud

The USGS's LiDAR of Los Angeles (2016, 75 billion points, 3DEP, public domain), an Entwine Point Tile read by its
`ept.json`: its octree's hierarchy files loaded as the camera reaches them, each node's LAZ file decoded in the
workers, as a COPC file's chunks are. See [EPT](../layers/pointclouds#ept).

<LiveExample slug="pointcloud-ept" react height="520px" />

<ExampleCalls slug="pointcloud-ept" />

::: code-group

<<< @/../examples/pointcloud-ept/main.ts [TypeScript]

<<< @/../examples/react/pointcloud-ept/main.tsx [React]

<<< @/../examples/python/pointcloud-ept.py [Python]

<<< @/../examples/react-native/pointcloud-ept/main.tsx [React Native]

<<< @/../examples/element/pointcloud-ept/index.html [Web component]

<<< @/../examples/element/pointcloud-ept/main.ts [Web component (script)]

:::
