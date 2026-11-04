# A virtual point cloud

Four tiles of the IGN's LiDAR HD in the heart of Paris (4 km², some 64 million points, Licence Ouverte): four COPC
files on the Géoplateforme, listed in a Virtual Point Cloud. A VPC is a STAC ItemCollection, as PDAL wrench and QGIS
write it: a GeoJSON feature for each file, with its box and the link to its file.

`addPointCloud({ url: 'paris.vpc' })` reads it once and opens the files in view, those nearest the center first, as
[a survey cut in tiles](../layers/pointclouds#a-survey-cut-in-tiles) does: one point budget and one level of detail
for all of them. Colored by class, with Eye-Dome Lighting. In Python, the VPC is read from the disk and given to the
page with `vpc_files`.

<LiveExample slug="vpc" react height="520px" />

<ExampleCalls slug="vpc" />

::: code-group

<<< @/../examples/vpc/main.ts [TypeScript]

<<< @/../examples/react/vpc/main.tsx [React]

<<< @/../examples/python/vpc.py [Python]

<<< @/../examples/react-native/vpc/main.tsx [React Native]

<<< @/../examples/shared/vpc.ts [shared/vpc.ts]

<<< @/../examples/element/vpc/index.html [Web component]

<<< @/../examples/element/vpc/main.ts [Web component (script)]

:::
