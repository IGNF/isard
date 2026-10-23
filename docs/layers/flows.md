# Flows: wind, currents

```ts
import { windFields } from 'isard';

// A model's GRIB2 file (or a classic NetCDF one) read in a worker: its grids, then its wind's components by time
const grids = await map.readGrids('gfs-wind-10m.grib2'); // a URL, or the file's bytes
const wind = map.addFlow({
  fields: windFields(grids), // or field: { width, height, u, v, bounds }, the components as arrays (m/s)
  time: Date.UTC(2026, 9, 22, 6),
  colors: [[0, '#3a6fb0'], [10, '#d6e27a'], [25, '#d2374a']], // by speed (m/s), up to 8
  width: 1.5,                // CSS pixels
  speed: 60,                 // pixels a second on screen for 10 m/s, at any zoom
  density: 60,               // particles moving for each 100 × 100 CSS pixels
  trail: 24,                 // positions of a trail, one each 60th of a second
});

wind.setTime(Date.UTC(2026, 9, 22, 9)); // between two of the model's hours: the field goes from one to the other
wind.pause();                // the particles stop where they are; wind.play() again
wind.step(1 / 60);           // a step at once (a still image after so many)
```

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

## A model's hours

`fields` are fields at their times (`{ time, field }`, on one grid: a model's hours), `time` the time shown. Between
two of them, the layer's field is their linear mix at the time; before the first and after the last, theirs. Only the
two around the time are on the engine, sent when the time passes one; the particles go on as the time changes
(`setTime`), and on a new field of the same grid (`setField`, `setFields`).

## From the model's files

`map.readGrids` reads a file into its grids (`Grid`: name, CF standard name, units, level, the time it is valid at,
corners, values from north to south and west to east), in a worker, with the grid module (`isard_grid_bg.wasm`,
loaded with the first file):

- GRIB2 on a regular latitude/longitude grid, its values packed simply, in groups or in groups of spatial differences
  (NOAA's GFS packs them so), with or without a bitmap;
- classic NetCDF (NetCDF-3) with the CF conventions: scale, offset, fill values, times "since" a date, one grid for each
  time and level.

GRIB2 packed in JPEG 2000 or PNG and NetCDF-4 (HDF5) files are not read: convert them first (`cdo -f grb2 copy`,
`nccopy -k classic`). `windFields` pairs the east and north components by time at one level (by their standard names,
`eastward_wind`…, or names, `UGRD`, `u10`…; `u` and `v` to name others: an ocean's currents).

A field can also come from an image (`flowFieldFromImage`, `flowFieldsFromImage` for several one under the other): the
east component in red, the north one in green, each scaled to its range, as wind maps often ship them.

The [Wind](../examples/wind) example reads NOAA's GFS from its GRIB2 file; the
[roadmap](../guide/roadmap#fluids-on-the-globe) has the flow through the streets of a city.
