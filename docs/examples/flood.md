# Rising water

The Seine rising through Paris: a ground shader (`map.addGround`) paints the water over the ground wherever a level
stands over it, coloured by its depth, from the IGN's terrain model (RGE ALTI), read once from the Géoplateforme's WMS
as a grid of raw floats (`image/x-bil;bits=32`, about 1400 × 790 points 7 m apart) and handed to the shader as an
`r32f` texture, sampled linearly between its points. The BD TOPO buildings of PLAN IGN's vector tiles stand in the
water (`vectors({ extraLayers })`: a `fill-extrusion` layer on `bati_surf`, which the style draws flat). A slider sets the level on the Austerlitz scale, as Paris reads the Seine (its
zero 25.92 m above the IGN's sea level); buttons take the usual level and the floods of June 2016 (6.10 m) and January
1910 (8.62 m). Only the level's uniform changes as it moves; the flooded area and the depth under the cursor are worked
out from the same grid in the page.

The water is one flat level, a "bathtub" model: the Seine's slope through Paris is left out, and low ground behind the
banks floods as soon as the level passes it, even where the river would not reach. A flood model's levels by river
section, a texture of a few KB updated at each step, would draw the same way (see [ground shaders](../layers/ground)).

<LiveExample slug="flood" height="600px" />

<ExampleCalls slug="flood" />

::: code-group

<<< @/../examples/flood/main.ts [TypeScript]

<<< @/../examples/react/flood/main.tsx [React]

<<< @/../examples/python/flood.py [Python]

<<< @/../examples/react-native/flood/main.tsx [React Native]

<<< @/../examples/shared/flood.ts [shared/flood.ts]

<<< @/../examples/element/flood/index.html [Web component]

<<< @/../examples/element/flood/main.ts [Web component (script)]

:::
