# Elevation profile

The relief along a line, from Chamonix (1,035 m) up to the Aiguille du Midi (3,842 m), over the IGN's orthophotos and
relief (`preset: 'ign-ortho-3d'`). The line lies on the relief (`addLines`); its two ends are pins to drag (`Marker`
with `draggable`). The relief is sampled at 240 points along it with `map.elevationAt`, from the relief tiles the map
holds: as fine as those loaded there, so the profile is sampled again each time the map has loaded finer ones (`idle`).
The chart gives the line's length, its lowest and highest points, what it climbs and descends; the cursor over it puts
a dot on the map at that point of the line (`addCircles`).

A summit is as sharp as the relief tiles loaded around it: from afar, the Aiguille du Midi's spire reads a hundred
metres lower than it stands. Zoom in on it and the profile follows.

<LiveExample slug="profile" react height="600px" />

<ExampleCalls slug="profile" />

::: code-group

<<< @/../examples/profile/main.ts [TypeScript]

<<< @/../examples/react/profile/main.tsx [React]

<<< @/../examples/python/profile.py [Python]

<<< @/../examples/react-native/profile/main.tsx [React Native]

<<< @/../examples/shared/profile.ts [shared/profile.ts]

<<< @/../examples/element/profile/index.html [Web component]

<<< @/../examples/element/profile/main.ts [Web component (script)]

:::
