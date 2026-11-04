# The Moon

A map of another body: the globe takes the Moon's radius, without atmosphere nor Earth basemap. The Lunar
Reconnaissance Orbiter's wide-angle mosaic comes from NASA's Moon Trek in longitudes and latitudes, reprojected in the
page into Web Mercator tiles (`grid: 'equirectangular'`), over the relief of LOLA's terrain model (`terrain: true` on
the Moon); the Apollo landing sites are circles and labels. The buttons fly to pitched views of the craters Tycho and
Copernicus, 4 to 5 km deep (`#tycho`, `#copernicus` in the URL open them). A click flies to the point.

<LiveExample slug="moon" react height="520px" />

<ExampleCalls slug="moon" />

::: code-group

<<< @/../examples/moon/main.ts [TypeScript]

<<< @/../examples/react/moon/main.tsx [React]

<<< @/../examples/python/moon.py [Python]

<<< @/../examples/react-native/moon/main.tsx [React Native]

<<< @/../examples/element/moon/index.html [Web component]

<<< @/../examples/element/moon/main.ts [Web component (script)]

:::
