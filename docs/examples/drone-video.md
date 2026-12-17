# A drone's video

A drone's video thrown onto the ground from the camera each frame was taken from, as its KLV metadata says
(`addVideo` with `klv`): Esri's sample video for Full Motion Video, a drone at about 2900 m following a truck on the
Interstate 25 south of Cheyenne (Wyoming) for 148 s, over the USDA's aerial photography (NAIP, from the USGS National
Map) and the Terrain Tiles' relief. The map follows the frame's center from the drone's side, as the video plays: tick
the box off to look round.

The KLV packets (MISB ST 0601), five a second, give the platform's place and attitude, the sensor's angles relative to
it, its fields of view (3° across: a footprint of about 120 m at 2 km) and the point at the frame's center. The camera
stands at the sensor's altitude above sea level and looks at that center, at the relief's altitude there; between two
packets, it is interpolated at the video's time. The map's view comes from the same packets (`video.getPackets()`, kept once the engine has read them): the
frame's center and the bearing from the drone to it, between the packets round the video's time (`chase`, in the
data's file). React Native and Python have no hold on the video, which plays in the map's page: they show the whole
stretch of highway, the video going down it. See [A drone's video](../guide/video#a-drone-s-video).

The video (1280 × 720, 18 MB in H.264, without its sound) and its packets are served from isard-data; Esri publishes
the sample for trying out ArcGIS's Full Motion Video (ArcGIS Online), without stating a licence.

<LiveExample slug="drone-video" height="560px" />

<ExampleCalls slug="drone-video" />

::: code-group

<<< @/../examples/drone-video/main.ts [TypeScript]

<<< @/../examples/react/drone-video/main.tsx [React]

<<< @/../examples/python/drone-video.py [Python]

<<< @/../examples/react-native/drone-video/main.tsx [React Native]

<<< @/../examples/element/drone-video/index.html [Web component]

<<< @/../examples/element/drone-video/main.ts [Web component (script)]

<<< @/../examples/shared/drone-video.ts [The data]

:::
