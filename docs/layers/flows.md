# Flows: wind, currents

::: code-group

```ts [TypeScript]

// A model's GRIB2 file (or a classic NetCDF one) read in a worker: its grids, then its wind's components by time
const grids = await map.readGrids('gfs-wind-10m.grib2'); // a URL, or the file's bytes
const wind = map.addFlow({
  fields: map.windFields(grids), // or a field alone: { width, height, u, v, bounds }, the components as arrays (m/s)
  time: Date.UTC(2026, 9, 22, 6),
  colors: [[0, '#3a6fb0'], [10, '#d6e27a'], [25, '#d2374a']], // by speed (m/s), up to 8
  width: 1.5,                // CSS pixels
  speed: 60,                 // pixels a second on screen for 10 m/s, at any zoom
  density: 60,               // particles moving for each 100 × 100 CSS pixels
  trail: 24,                 // positions of a trail, one each 60th of a second
});

wind.setTime(Date.UTC(2026, 9, 22, 9)); // between two of the model's hours: the field goes from one to the other
wind.setPlaying(false);      // the particles stop where they are; setPlaying(true) again
wind.step(1 / 60);           // a step at once (a still image after so many)
```

```python [Python]
import datetime

UTC = datetime.timezone.utc

# A model's GRIB2 file (or a classic NetCDF one) read in a worker: its grids, then its wind's components by time
grids = m.read_grids("gfs-wind-10m.grib2")  # a URL, or the file's bytes
wind = m.add_flow(
    fields=m.wind_fields(grids),  # or a field alone {"width", "height", "u", "v", "bounds"}, as lists (m/s)
    time=datetime.datetime(2026, 10, 22, 6, tzinfo=UTC),
    colors=[[0, "#3a6fb0"], [10, "#d6e27a"], [25, "#d2374a"]],  # by speed (m/s), up to 8
    width=1.5,                 # CSS pixels
    speed=60,                  # pixels a second on screen for 10 m/s, at any zoom
    density=60,                # particles moving for each 100 × 100 CSS pixels
    trail=24,                  # positions of a trail, one each 60th of a second
)

# Between two of the model's hours: the field goes from one to the other
wind.set_time(datetime.datetime(2026, 10, 22, 9, tzinfo=UTC))
wind.set_playing(False)        # the particles stop where they are; set_playing(True) again
wind.step(1 / 60)              # a step at once (a still image after so many)
```

:::

Particles carried by a field of velocities, their trails drawn on the globe and the relief and animated, colored by
their speed: a wind map, ocean currents. The field is a grid of longitudes and latitudes, from west to east and from
north to south, with the east (`u`) and north (`v`) components at each point (m/s; not a number where there is none).
A last column one step short of 360° goes round the world, as a global model's grid does (GFS, ECMWF); a field of a
region stops at its bounds.

A field is one instant: the wind at an hour, a velocity at each point. The particles make it seen, as smoke shows the
air in a wind tunnel: they follow its directions and its speeds, sped up and the same on screen at any zoom, but the
time they move in is the screen's, not the model's (a parcel of air at 10 m/s goes 36 km in an hour). The model's time
is `time` alone ([a model's hours](#a-model-s-hours)).

The particles are born in the view, on screen (not behind the globe), as many as its area takes (`density`), at most
`particles` (16384 by default): the screen is as dense at any zoom. Each step moves them by the field at their position
(bilinear) at a speed on screen that does not depend on the zoom, and gives a new life to those too old, out of the
field or out of the view. The engine steps them in fixed steps of a 60th of a second (several at a low frame rate),
so that the trails are as long in time at any frame rate; their last positions are kept on the GPU and drawn as
segments in 3D, so that they stay where they are as the camera moves.

A layer that plays steps its particles at every animation frame, and has the map drawn again only when the field
carried some of them: with none in view (a field of a region panned away, the streets' wind below street level), the
map idles. Only the trails of the particles that moved are drawn, not all of `particles`. On a laptop, 16384 particles
with trails of 24 positions keep 60 frames a second.

## A model's hours

`fields` are fields at their times (`{ time, field }`, on one grid: a model's hours), `time` the time shown. Between
two of them, the layer's field is their linear mix at the time; before the first and after the last, theirs. Only the
two around the time are on the engine, sent when the time passes one; the particles go on as the time changes
(`setTime`), and on a new field of the same grid (`setFields`). With `clock: true` the fields follow the
map's time instead (`map.setTime`, `play`): the wind of the hour the map shows.

`setStyle` changes `colors`, `width`, `opacity` (0.9), `height` (metres over the ground, 0), `speed` and `density`;
`playing: false` makes the layer still from the start (`setPlaying` after). The map steps a layer that plays in each
frame it draws, by the time since the frame before: the layer's fields are read at its time (or the map's) by the
engine, nothing of it runs on the page.

## From the model's files

`map.readGrids` reads a file into its grids (`Grid`: name, CF standard name, units, level, the time it is valid at,
corners, values from north to south and west to east), in a worker, with the grid module (`isard_grid_bg.wasm`,
loaded with the first file):

- GRIB2 on a regular latitude/longitude grid, its values packed simply, in groups or in groups of spatial differences
  (NOAA's GFS packs them so), or with CCSDS (Météo-France's AROME and ECMWF's open data pack them so), with or without
  a bitmap;
- classic NetCDF (NetCDF-3) with the CF conventions: scale, offset, fill values, times "since" a date, one grid for each
  time and level.

GRIB2 packed in JPEG 2000 or PNG and NetCDF-4 (HDF5) files are not read: convert them first (`cdo -f grb2 copy`,
`nccopy -k classic`). `map.windFields` pairs the east and north components by time at one level, of one member of an
ensemble and over one region (by their standard names, `eastward_wind`…, or names, `UGRD`, `u10`…; `u`, `v`, `level` and
`member` to choose others: an ocean's currents, the wind at 100 m). It throws when several north components could go with
an east one and none has its name.

## In a city's streets

::: code-group

```ts [TypeScript]

const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors(); // the city, its buildings raised
const streets = map.addStreetWind({ styleUrl: OPENFREEMAP_STYLES.liberty, wind: [4, 2], speed: 120 });
// The model's wind at the map's center at an hour: the streets' flow turns with it at once
const fields = map.windFields(await map.readGrids('gfs-wind-10m.grib2'));

streets.setWind(map.windAt(fields, Date.UTC(2026, 9, 22, 12), map.getCamera().center) ?? [0, 0]);
```

```python [Python]
import datetime

isard = m.module("isard")
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))

tiles.vectors()  # the city, its buildings raised
streets = m.add_street_wind(style_url=ref("OPENFREEMAP_STYLES.liberty"), wind=[4, 2], speed=120)
# The model's wind at the map's center at an hour: the streets' flow turns with it at once
fields = isard.wind_fields(m.read_grids("gfs-wind-10m.grib2"))
noon = datetime.datetime(2026, 10, 22, 12, tzinfo=datetime.timezone.utc)

streets.set_wind(isard.wind_at(fields, noon, m.get_camera().get("center")))
```

:::

`map.addStreetWind` draws the wind through the streets around the view, its particles at street level
(`height`, 3 metres by default) hidden by the buildings in front of them. The buildings of the style's vector tiles
(`styleUrl`; `layers`, their `building` and `bati_surf` layers by default) are laid on a grid of `cell` metres (4) over a square of `size` metres
(1200) around the view's center, and the flow of the air round them is a potential flow: it goes round the blocks,
faster through the narrow streets, slowed in front of a wall, still in a closed courtyard. There is no wake behind the
buildings, nor eddies: a potential flow has none, it shows where the air can go rather than a simulation's gusts. It is
solved on a decoding worker by the grid module (`isard_layers::fields::street_wind`: the style and its tiles
downloaded there, some 300 sweeps over 300 × 300 cells, a fraction of a second), from street
level (`minZoom`, 15) and again when the view leaves the square's middle; below street level, the particles go.

The flow is linear in the wind far away: the flows of a wind towards the east and of one towards the north make any
other one, so `setWind` turns or strengthens it at once, nothing computed again: the two flows are on the engine,
a new wind is two numbers it mixes them by. `map.windAt` gives a model's wind at a
place and a time, between two of its hours their mix. `ready` resolves once the first square's flow is there.

A field can also come from an image (`map.flowFieldsFromImage`, `count` of them one under the other): the
east component in red, the north one in green, each scaled to its range, as wind maps often ship them.

The [Wind](../examples/wind) example reads NOAA's GFS from its GRIB2 file, [Wind over France](../examples/wind-france)
Météo-France's AROME from its own (CCSDS-packed); [Wind in the
streets](../examples/wind-streets) blows it through the streets around the Louvre at the hour of a clock.
