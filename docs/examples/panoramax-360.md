# Panoramax 360°

A walk in the 360° photos of [Panoramax](https://panoramax.fr) along the Seine and the Louvre: a survey car's sequence
of the IGN's instance, read around the photo the walk starts at (`panoramaxSequence(…, { around })`), each photo
projected onto OpenFreeMap's city around (`addPanoramas({ photos })`). Drag to look around; the wheel, Z and S or the
buttons go to the next photos; **Leave** goes up, the photo still projected onto its street. See
[Panoramax](../guide/streetview#panoramax).

<LiveExample slug="panoramax-360" react height="560px" />

<ExampleCalls slug="panoramax-360" />

::: code-group

<<< @/../examples/panoramax-360/main.ts [TypeScript]

<<< @/../examples/react/panoramax-360/main.tsx [React]

<<< @/../examples/python/panoramax-360.py [Python]

<<< @/../examples/react-native/panoramax-360/main.tsx [React Native]

<<< @/../examples/element/panoramax-360/index.html [Web component]

<<< @/../examples/element/panoramax-360/main.ts [Web component (script)]

:::
