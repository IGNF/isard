# A BIM building

A building modelled in COLLADA (iTowns' sample building, exported from Blender), read into a glTF binary in the page
by `loadCollada` (`isard/formats`) and set on the IGN's orthophotos and relief with `addModels`, as iTowns' COLLADA
example sets it: on the plateau of the Mézenc, turned 36°, a fifth larger. See [COLLADA and BIM
models](../layers/models#collada-and-bim-models).

<LiveExample slug="bim" react height="520px" />

::: code-group

<<< @/../examples/bim/main.ts [TypeScript]

<<< @/../examples/react/bim/main.tsx [React]

<<< @/../examples/python/bim.py [Python]

<<< @/../examples/react-native/bim/main.tsx [React Native]

:::
