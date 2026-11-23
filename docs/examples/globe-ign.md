# Globe IGN

The IGN's data on the globe: the orthophotos over the relief (RGE ALTI), PLAN IGN's vector tiles drawn over them as
geometry rather than images, as Mapbox GL and MapLibre draw their globe (`vectors()`: its roads and water stay
vectors, sharp at any zoom and pitch on the relief; its land fills left out), its labels, its buildings raised to their height wherever the map goes (`extrusions`, from the same tiles), a
scale, a minimap, the navigation buttons and a search of the Géoplateforme's places (type a place, pick it, the map
flies there).

<LiveExample slug="globe-ign" height="560px" />

<ExampleCalls slug="globe-ign" />

In React, the layers are `<Layer>` components and the scale, minimap, navigation and search `<Control>`.

::: code-group

<<< @/../examples/globe-ign/main.ts [TypeScript]

<<< @/../examples/react/globe-ign/main.tsx [React]

<<< @/../examples/python/globe-ign.py [Python]

<<< @/../examples/react-native/globe-ign/main.tsx [React Native]

<<< @/../examples/element/globe-ign/index.html [Web component]

<<< @/../examples/element/globe-ign/main.ts [Web component (script)]

:::
