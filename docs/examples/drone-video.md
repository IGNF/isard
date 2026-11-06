# A drone's video

An infrared video thrown onto the ground from the camera each frame was taken from, as its KLV metadata says
(`addVideo` with `klv`): an extract of the MISB's test sample "Night Flight IR", the approach to a building near Cold
Lake (Alberta) from 4 km and the flight over it, over EOX's Sentinel-2 cloudless imagery and the Terrain Tiles' relief.

The KLV packets (MISB ST 0601) give, frame by frame, the platform's place and attitude, the sensor's angles relative to
it, its fields of view and the point at the frame's center. The camera stands at the sensor's altitude above sea level
and looks at that center, at the relief's altitude there; between two packets, it is interpolated at the video's
time. The sample has a packet every few seconds, and its angles disagree with its centers by degrees: aimed at the
centers, the video lands on the building the sensor follows. See [A drone's video](../guide/video#a-drone-s-video).

The extract (100 s, 6 MB in H.264) and its packets are served from isard-data; the sample's origin and licence are
not stated where it is published (samples.ffmpeg.org).

<LiveExample slug="drone-video" react height="560px" />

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
