# Flows: wind, currents

```ts
import { flowFieldFromImage } from 'isard';

// A field as an image: the east component in red, the north one in green, scaled to their ranges (m/s)
const field = await flowFieldFromImage('gfs-wind.png', {
  bounds: [0, -90, 359.5, 90], // west, south, east, north of the corner points (degrees)
  u: [-41, 36],
  v: [-47, 41],
});
const wind = map.addFlow({
  field,                   // or { width, height, u, v, bounds }: the components as arrays (m/s)
  colors: [[0, '#3a6fb0'], [10, '#d6e27a'], [25, '#d2374a']], // by speed (m/s), up to 8
  width: 1.5,              // CSS pixels
  speed: 60,               // pixels a second on screen for 10 m/s, at any zoom
  density: 60,             // particles moving for each 100 × 100 CSS pixels
  trail: 24,               // positions of a trail, one each 60th of a second
});

wind.pause();              // the particles stop where they are; wind.play() again
wind.step(1 / 60);         // a step at once (a still image after so many)
wind.setField(next);       // another field: on the same grid the particles go on, on another one they start again
```

A model's hours, mixed as a clock runs:

```ts
import { flowFieldsFromImage } from 'isard';

// Nine fields one under the other in one image: the run of 00:00 UTC every 3 hours
const fields = await flowFieldsFromImage('gfs-wind-24h.png', { bounds, u, v, count: 9 });
const run = Date.UTC(2026, 9, 22);
const wind = map.addFlow({
  fields: fields.map((field, k) => ({ time: run + k * 3 * 3_600_000, field })),
  time: run + 6 * 3_600_000,
});

wind.setTime(run + 7.5 * 3_600_000); // halfway between 06:00 and 09:00: the field goes from one to the other
```

Between two of the fields (on one grid), the layer's field is their linear mix at the time; before the first and after
the last, theirs. Only the two around the time are on the engine, sent when the time passes one; the particles go on
as the time changes.

Particles carried by a field of velocities, their trails drawn on the globe and the relief and animated, colored by
their speed: a wind map, ocean currents. The field is a grid of longitudes and latitudes, from west to east and from
north to south, with the east (`u`) and north (`v`) components at each point (m/s; not a number where there is none).
A last column one step short of 360° goes round the world, as a global model's grid does (GFS, ECMWF); a field of a
region stops at its bounds.

The particles are born in the view, on screen (not behind the globe), as many as its area takes (`density`), at most
`particles` (16384 by default): the screen is as dense at any zoom. Each step moves them by the field at their position
(bilinear) at a speed on screen that does not depend on the zoom, and gives a new life to those too old, out of the
field or out of the view. The engine steps them in fixed steps of a 60th of a second (several at a low frame rate),
so that the trails are as long in time at any frame rate; their last positions are kept on the GPU and drawn as
segments in 3D, so that they stay where they are as the camera moves.

A layer that plays asks for a frame at every animation frame (the map is then never idle; `pause` it to stop). On a
laptop, 16384 particles with trails of 24 positions keep 60 frames a second.

GRIB2 or NetCDF files are read once into an image or arrays (as the [Wind](../examples/wind) example's were, from
NOAA's GFS with ecCodes); the [roadmap](../guide/roadmap#fluids-on-the-globe) has the flow through the streets of a
city and the hours blended as a clock runs.
