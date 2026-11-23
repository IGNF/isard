# Panoramax

The open street-level photos of the IGN and OpenStreetMap France ([Panoramax](https://panoramax.fr)) over Paris in 3D:
their sequences in orange and a dot at each photo, drawn from Panoramax's own style over OpenFreeMap's city. A dot
clicked reads its photo from Panoramax's API and stands it where it was taken, facing its way; **Before** and
**After** walk along its sequence. **From there** puts the eye in its place, looking through it: the photo left of a line you drag, the 3D map right of
it; for a 360° photo, its sequence walked in instead, each photo projected onto the city around (`addPanoramas`), the
wheel, Z and S going from one to the next. See [Panoramax](../guide/streetview#panoramax).

<LiveExample slug="panoramax" height="560px" />

<ExampleCalls slug="panoramax" />

::: code-group

<<< @/../examples/panoramax/main.ts [TypeScript]

<<< @/../examples/react/panoramax/main.tsx [React]

<<< @/../examples/python/panoramax.py [Python]

<<< @/../examples/react-native/panoramax/main.tsx [React Native]

<<< @/../examples/element/panoramax/index.html [Web component]

<<< @/../examples/element/panoramax/main.ts [Web component (script)]

:::
