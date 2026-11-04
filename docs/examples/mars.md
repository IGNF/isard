# Mars

A map of another body with an atmosphere: the globe takes the radius of Mars and its thin halo of dust, a butterscotch
glow at the limb. The Viking colour mosaic (MDIM 2.1) comes from NASA's Mars Trek in longitudes and latitudes,
reprojected in the page into Web Mercator tiles (`grid: 'equirectangular'`); Olympus Mons, Valles Marineris and the
landing sites are circles and labels, hidden past the horizon. MOLA's terrain model lifts the ground (`terrain: true`
on Mars): the buttons fly to Olympus Mons, 21 km high, and down the canyons of Valles Marineris (`#olympus-mons`,
`#valles-marineris` in the URL open them). A click flies to the point.

<LiveExample slug="mars" react height="520px" />

<ExampleCalls slug="mars" />

::: code-group

<<< @/../examples/mars/main.ts [TypeScript]

<<< @/../examples/react/mars/main.tsx [React]

<<< @/../examples/python/mars.py [Python]

<<< @/../examples/react-native/mars/main.tsx [React Native]

<<< @/../examples/element/mars/index.html [Web component]

<<< @/../examples/element/mars/main.ts [Web component (script)]

:::
