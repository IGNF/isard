# A BIM building

A building modelled in COLLADA (iTowns' sample building, exported from Blender), read into a glTF binary in the page
by `loadCollada` (`isard/formats`) and set on the IGN's orthophotos and relief with `addModels`, turned to lie
along the orthophoto's building: on the plateau of the Mézenc, turned 36°, a fifth larger. The buttons drape the orthophotos on it
(`setDrape`): on the faces looking up, its roofs and terraces, or on every face; the orthophotos a raster layer off the
ground (`ground: false`), drawn on the model only. See [COLLADA and BIM models](../layers/models#collada-and-bim-models)
and [Rasters draped on them](../layers/models#rasters-draped-on-them).

<LiveExample slug="bim" height="520px" />

<ExampleCalls slug="bim" />

::: code-group

<<< @/../examples/bim/main.ts [TypeScript]

<<< @/../examples/react/bim/main.tsx [React]

<<< @/../examples/python/bim.py [Python]

<<< @/../examples/react-native/bim/main.tsx [React Native]

<<< @/../examples/element/bim/index.html [Web component]

<<< @/../examples/element/bim/main.ts [Web component (script)]

:::
