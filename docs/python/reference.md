# Reference

<!-- Made by packages/python/scripts/reference.py from the package's docstrings: not to edit -->

The `isard-map` package (2.38.1): what it defines itself. Every other method of isard's map and of the objects it gives is called as [the whole API](./api) says, by its name in snake_case.

## `Map(center=(2.35, 46.6), zoom=5, pitch=0, bearing=0, basemap=None, height='500px', **more)`

`basemap`: a name of isard's (`'ign-plan'`, `'ign-ortho'`, `'osm-liberty'`…); `more`: other options of
`GeoMap.create` (`terrain`, `projection`, `sun`, `quality`…), in snake_case or camelCase

| Trait | |
|---|---|
| `options` | The map's options at its creation (`GeoMapOptions` of isard, in camelCase): set by the constructor |
| `layers` | The map's layers, the last on top: `map.add`'s options with an `id` (set them with `add_…`, `remove`) |
| `camera` | Where the map stopped last (read only): `center`, `zoom`, `pitch`, `bearing` |
| `height` | The height of the map in the notebook (CSS) |

### `add(type, data=None, id=None, **settings)`

Adds a layer of a kind of `map.add` (`'circles'`, `'lines'`, `'fills'`, `'extrusions'`, `'tiles3d'`,
`'models'`…) with its options; its id, given or made, is returned. A layer of the same id is replaced.

### `add_tiles3d(url, **style)`

A 3D Tiles tileset (`tileset.json`): `max_screen_space_error`, `opacity`

### `set_data(id, data)`

A layer's data, given anew (the layer kept, its data set in place)

### `remove(id)`

Takes a layer away

### `m.js`

isard's map itself, as a handle: its methods that the widget defines under the same name
(`m.js.add_extrusions(...)` answers the layer's handle) and its properties
(`m.js.set("hover_picking", {"layers": [layer], "radius": 4})`)

### `new(name, *args, **kwargs)`

One of isard's classes made in the page: `m.new("Marker", draggable=True).set_lon_lat(...).add_to(m)`

### `module(name)`

An entry point of isard, its functions called in the page: `m.module("isard/geoplateforme").batiments3d()`

### `on_click(callback)`

Calls `callback` with each click: `point` (pixels), `lon_lat`, and `feature` (its layer's `layer` id and
`properties`) when one of the layers is under it

### `add_circles(data, color=unset, radius=unset, stroke_color=unset, stroke_width=unset, blur=unset, alignment=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, **more)`

Discs from GeoJSON points, styled per feature

color: CSS color (default `#000`)
radius: CSS pixels (default 5)
stroke_color: The stroke's CSS color (default `#fff`)
stroke_width: CSS pixels (default 0)
blur: The share of the circle, its stroke included, its edge fades over, 0 to 1 (MapLibre's `circle-blur`): 0
    sharp, 1 opaque at its center only, a glow; the fill fades into the stroke over the same width (default 0)
alignment: `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
    `circle-pitch-alignment`)
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs

### `add_extrusions(data, color=unset, height=unset, base=unset, roof=unset, roof_height=unset, facades=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, drape=unset, **more)`

Extruded polygons (buildings), styled per feature like the other feature layers, coming in tiles (or one
set): an application loading a tiled source (BD TOPO vector tiles…) hands each tile's buildings to
`set_tile` and drops them with `remove_tile`. Colored by their color, by a value per building through
the ramp (water at a building), or by the node values of a network layer (`link_network`: the travel
time to each building, recolored with the network)

color: CSS color (default `#e4e1dc`)
height: Height of the roof over the ground, metres (default 6)
base: Height of the foot of the walls, metres (default 0)
roof: Its roof's shape (default `flat`): one of OpenStreetMap's `roof:shape` (hipped, gabled, pyramidal,
    mansard; the others drawn as the nearest of them), or `generated` from its outline (hipped or gabled under
    450 m², a mansard under 3000 m², flat past that). Fitted into the building's height, at most half of it
roof_height: Its roof's height over the walls' top, metres (default: as its slopes make it)
facades: The walls show their windows: glass by day, some lit at night (default false: only the lit ones)
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs
drape: A raster layer draped on the roofs (`set_drape`): an ortho or a solar potential

### `add_fills(data, color=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, **more)`

Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground

color: CSS color (default `#000`)
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs

### `add_lines(data, color=unset, width=unset, dash=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, altitude_reference=unset, **more)`

Lines from GeoJSON (line strings, and polygon outlines), styled per feature

color: CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`)
width: CSS pixels (default 1)
dash: Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs
altitude_reference: Lines in space: each point at its third coordinate, metres above the ground (`'ground'`)
    or above the sea (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from
    a roof to the street, a flight path, a cable). Without it, the lines lie on the ground (their third
    coordinates left out)

### `add_symbols(data, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, height=unset, occluded=unset, text=unset, font=unset, size=unset, placement=unset, color=unset, halo_color=unset, halo_width=unset, anchor=unset, offset=unset, max_width=unset, line_height=unset, overlap=unset, text_optional=unset, icon=unset, icon_size=unset, icon_anchor=unset, icon_offset=unset, icon_rotate=unset, icon_rotation_alignment=unset, icon_overlap=unset, icon_optional=unset, icon_text_fit=unset, icon_text_fit_padding=unset, icon_color=unset, icon_opacity=unset, **more)`

Text labels and icons from GeoJSON: at points, at the middle of lines, at the center of polygons, placed by
        the engine every frame without overlaps (the labels of the top layer first, each layer's in data
        order), drawn with a halo, standing on the relief. The icons are the map's images (`map.addImage`, a
        vector basemap's sprite), beside their text or stretched around it

        opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
        min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
        max_zoom: The zoom the layer stops showing at (excluded)
        visible: Whether the layer shows at all
        filter: Features labelled; the others not (default all)
        height: Metres over the ground the label stands at (default 0): on a floor of a building, over a roof
        occluded: The labels hidden by what stands before them on a flat map too: the buildings, trees and models
            (default false: drawn over them; in relief, the hills hide them either way). A label in a building then
            needs its `height` on its roof
        text: The text: a string (`
` breaks lines) or runs with their own scale and font; empty: no label
        font: A font of the map's glyphs (default `Noto Sans Regular`; also Bold and Italic with the default glyphs)
        size: CSS pixels, or zoom stops (default 12)
        placement: `'point'` (default): horizontal text; `'line'`: along the line at its middle, kept upright
        color: CSS color of the text (default `#000`)
        halo_color: CSS color of the halo around the text (default `#fff`)
        halo_width: CSS pixels (default 0)
        anchor: Side of the text at the anchor (default `'center'`)
        offset: Shift, ems (default [0, 0])
        max_width: Wrapping width, ems (default 10)
        line_height: Ems (default 1.2)
        overlap: Shown even where it overlaps other labels, and hiding none (MapLibre's allow-overlap and
            ignore-placement); `'allow'`: shown even where it overlaps, still hiding the labels after it; `'ignore'`:
            shown only where it fits, hiding none (default false)
        text_optional: Shown without its icon where the icon does not fit (default false)
        icon: An image of the map (`map.addImage`); empty: none (default)
        icon_size: Scale of the image, or zoom stops (default 1)
        icon_anchor: Side of the icon at the anchor (default `'center'`)
        icon_offset: Shift, CSS pixels at size 1 (default [0, 0])
        icon_rotate: Degrees, clockwise (default 0)
        icon_rotation_alignment: `'viewport'`: facing the screen; `'map'`: turning with the map, along its line when
            placed on one; `'auto'` (default): `'map'` with the `'line'` placement
        icon_overlap: As `overlap`, for the icon (default false)
        icon_optional: Shown without its text where the text does not fit (default false)
        icon_text_fit: Stretched around its text: its width, its height, both (a road shield; `'none'` by default)
        icon_text_fit_padding: Room around the text of a fitted icon: top, right, bottom, left (CSS pixels, default 0)
        icon_color: Color of a signed distance field image (default black)
        icon_opacity: 0 to 1 (default 1)
        

### `add_volumes(data, opacity=unset, color=unset, floor=unset, ceiling=unset, floor_reference=unset, ceiling_reference=unset, radius=unset, width=unset, outline_color=unset, outline_width=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, **more)`

Volumes between a floor and a ceiling (airspace and safety areas, corridors, range rings): polygons as they
are, points as circles of a `radius`, lines as corridors of a `width`, each between its feature's
floor and ceiling (metres above the ground or the sea; flight levels through `flight_level`), drawn
translucent, hidden by the relief where it stands before them, picked; a point or a track tested
against them (`at`, `along`)

opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 0.35: translucent)
color: CSS color of its walls and caps (default `#1c7ed6`), translucent through `opacity`
floor: Metres of its floor above `floor_reference` (default 0)
ceiling: Metres of its ceiling above `ceiling_reference` (default 1000)
floor_reference: What its floor is measured from (default `'ground'`: a floor at 0 stands on the relief, SFC)
ceiling_reference: What its ceiling is measured from (default `'sea'`; a flight level: `flight_level`)
radius: A point's circle, metres (default 1000)
width: A line's corridor, metres across (default 1000)
outline_color: CSS color of the floor's and ceiling's edges along the walls (default the feature's color)
outline_width: CSS pixels (default 1.5; 0: none)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs

### `set_min_zoom(min_zoom)`

Lowest zoom the camera goes down to (default 0)

### `get_min_zoom(then=None)`

Lowest zoom the camera goes down to (default 0): the map's, as a handle (`then=` gives it as plain data)

### `set_max_zoom(max_zoom)`

Highest zoom the camera goes up to (default 22)

### `get_max_zoom(then=None)`

Highest zoom the camera goes up to (default 22): the map's, as a handle (`then=` gives it as plain data)

### `set_max_pitch(max_pitch)`

Highest pitch, degrees, up to 85 (default 70)

### `get_max_pitch(then=None)`

Highest pitch, degrees, up to 85 (default 70): the map's, as a handle (`then=` gives it as plain data)

### `set_background(background)`

Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth)

### `set_orthographic(orthographic)`

Seen through parallel rays (an orthographic projection): a top view or a section without vanishing lines,
at the scale the perspective has at the center (default false); on the plane only, the globe in
perspective

### `set_sky(sky)`

Space behind the globe: stars and atmosphere halo, fading out as the globe turns flat (default true)

### `set_atmosphere(atmosphere)`

Sky over the plane, seen when the camera is tilted towards the horizon, and the fog the ground fades into
(`MapLibre`'s `set_sky`); default none: the background color; undefined removes them

### `set_loading(loading)`

How tiles load and show (`LoadingMode`, default 'immediate')

### `set_collisions(collisions)`

What the camera does not go through (`Collisions`), the defaults for what is left out: the relief, 2 m
above it (`{}`)

### `set_projection(projection)`

The globe, Web Mercator's plane (`'mercator'`) or a projected CRS's (`'EPSG:2154'`…), default 'globe'

### `get_camera(then=None)`

The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees); while the collisions hold
it off what is in the way, the pitch and zoom asked for: as a handle (`then=` gives it as plain data)

### `set_camera(center=unset, zoom=unset, pitch=unset, bearing=unset)`

Puts the camera at once where `camera` says, what it leaves out kept: stops a flight, leaves a street-level
view, and the camera keeps this center as the relief comes in

center: Longitude and latitude (degrees)
zoom: Zoom level
pitch: Degrees from straight down, 0 to the map's `max_pitch`
bearing: Degrees clockwise from north

### `ease_to(center=unset, zoom=unset, pitch=unset, bearing=unset, duration=unset)`

Animated move to a camera: over `duration` milliseconds (or the options), ease-out by default, the bearing
turning the shortest way round; the destination's tiles load during the move (as Cesium does)

center: Longitude and latitude (degrees)
zoom: Zoom level
pitch: Degrees from straight down, 0 to the map's `max_pitch`
bearing: Degrees clockwise from north
duration: Milliseconds

### `fly_to(center=unset, zoom=unset, pitch=unset, bearing=unset, curve=unset, speed=unset, duration=unset)`

Flight to a camera that zooms out on its way and back in (van Wijk and Nuij's optimal path, as MapLibre's
`fly_to`): long moves stay readable. Pitch and bearing follow the progress

center: Longitude and latitude (degrees)
zoom: Zoom level
pitch: Degrees from straight down, 0 to the map's `max_pitch`
bearing: Degrees clockwise from north
curve: How far the flight zooms out on its way, as `MapLibre`'s `curve` (default 1.42)
speed: Average speed in screens per second when `duration` is not given (default 1.2)
duration: Milliseconds

### `fit_bounds(fit, padding=unset, pitch=unset, bearing=unset, max_zoom=unset, fly=unset, curve=unset, speed=unset, duration=unset)`

Moves the camera to frame a box: a ground box (`[west, south, east, north]`), or a box in space (a
building, a pipe underground: `{ bounds, bottom, top }`, altitudes in metres), all its corners within
the canvas less the padding, at the pitch and bearing given (default the current ones); an ease, a
flight with `fly`, a jump with `duration: 0`. Throws for a box that is not one (west past east, south
past north)

padding: Room left around the box, CSS pixels: one for all sides, or each (`top`, `right`, `bottom`, `left`;
    default 40)
pitch: The camera's pitch there, degrees (default the current one)
bearing: The camera's bearing there, degrees (default the current one)
max_zoom: The closest zoom, for a small box (default the map's)
fly: A flight zooming out on its way (`fly_to`, a far box), else an ease (`ease_to`); `duration=0` jumps
curve: How far the flight zooms out on its way, as `MapLibre`'s `curve` (default 1.42)
speed: Average speed in screens per second when `duration` is not given (default 1.2)
duration: Milliseconds

### `get_bounds(then=None)`

Longitudes and latitudes the view covers on the ground: `[west, south, east, north]`: as a handle (`then=`
gives it as plain data)

### `get_first_person(then=None)`

The street-level eye, if the camera is one (`set_first_person`): as a handle (`then=` gives it as plain
data)

### `set_first_person(lon_lat=unset, height=unset, bearing=unset, pitch=unset, fov=unset)`

Puts the camera at street level: an eye `height` metres above the ground, looking `bearing` and `pitch`,
the drag turning it around (the wheel narrows or widens its field of view); undefined gives back the
camera turning around a point, above where the eye stood, facing the same way

lon_lat: Where it stands: longitude and latitude (degrees)
height: Metres above the ground (default 1.7)
bearing: Degrees clockwise from north it looks to
pitch: Degrees from straight down: 90 level (the default), 180 straight up; 1 to 179
fov: Vertical field of view, degrees (default 75; 10 to 140)

### `project(lon_lat, height=0, then=None)`

Screen point (CSS pixels) of a position on the ground (the relief), or `height` metres above it, undefined
behind the camera: as a handle (`then=` gives it as plain data)

### `unproject(point, then=None)`

Position under a screen point (CSS pixels), undefined above the horizon: as a handle (`then=` gives it as
plain data)

### `surface_at(lon_lat, then=None)`

The height above the relief, in metres, of the top of what stands at a position: a roof, a mesh, 0 on the
bare ground; undefined where nothing of the last frame is there, or until measured: the scene is drawn
looking down at it after a frame and read back a frame or two later, the answer kept and measured
again every 250 ms at most (ask again on the next `render` event): as a handle (`then=` gives it as
plain data)

### `pick_surface(point, then=None)`

What is drawn under a screen point (CSS pixels), on the relief or standing on it (a roof, a wall, a mesh):
its position and its height above the relief, in metres; undefined where nothing was drawn. Read from
the last copy of the scene's depth (taken once the camera stops, a pixel every 4 CSS pixels): at once,
without waiting for the GPU: as a handle (`then=` gives it as plain data)

### `read_grids(source, options=None, then=None)`

The grids of a GRIB2 or classic NetCDF file (its URL, or its bytes): a weather or ocean model's fields on
grids of longitudes and latitudes, read on a decoding worker by the grid module (loaded with the first
file). GRIB2 on a regular latitude/longitude grid, packed simply, in groups or in groups of spatial
differences (NOAA's GFS); NetCDF-3 with the CF conventions. `wind_fields` pairs a wind's components
into the fields of `add_flow`; `options.signal` aborts the reading: as a handle (`then=` gives it as
plain data)

### `wind_fields(grids, which=None, then=None)`

The fields of a flow layer from grids: their east and north components (by their standard names
`eastward_wind`… or names `UGRD`, `u10`…; `which` names them) paired by time and level, at a level (by
default the first found: a model's 10 m wind), sorted by time: as a handle (`then=` gives it as plain
data)

### `wind_at(fields, time, lon_lat, then=None)`

The wind at a place and a time (east and north, m/s) from a model's fields (`wind_fields`): between two of
its hours, the mix of the two; undefined outside the fields or where they have none. The wind far away
of a city's streets (`StreetWindLayer.setWind`), as a clock runs: as a handle (`then=` gives it as
plain data)

### `get_quality(then=None)`

The map's quality: `'high'`, `'medium'` or `'low'` (as `GeoMapOptions.quality` says; `'auto'` the level it
stepped down to): as a handle (`then=` gives it as plain data)

### `set_quality(quality)`

Sets the map's quality (`GeoMapOptions.quality`); `'auto'` starts again from `'high'`

### `set_target_frame_rate(rate)`

The frames a second the map draws at most (`GeoMapOptions.targetFrameRate`); undefined: the display's rate

### `set_terrain(terrain)`

Relief under the basemap: true for the body's terrain model (on the Earth the worldwide Terrain Tiles,
NASA's on the Moon and Mars), one of the Earth's models by name (`'ign'`: France, RGE ALTI), its
options, or false (undefined) for none; on another body, its options with a `url`. Network layers are
draped on it

### `elevation_at(lon_lat, then=None)`

Altitude of the relief at a position, in metres (exaggeration included): from the copy of its tiles the map
keeps, as fine as the tiles loaded there; undefined without relief or where none is loaded yet: as a
handle (`then=` gives it as plain data)

### `set_time(time)`

The map's time: what the layers that follow it show (rasters by `{time}`, features and 3D Tiles by their
dates, winds and the sun with `clock`), held within the clock's range when it has one; a `'time'`
event

### `get_time(then=None)`

The map's time: as a handle (`then=` gives it as plain data)

### `play(speed=unset, range=unset, loop=unset, steps=unset, hold=unset)`

Runs the map's clock: from its time, at `speed` over `range` (from its start when the time is past it),
looping unless `loop: false`; a `'time'` event a frame

speed: The map's milliseconds a millisecond of the page: 3600 an hour a second (default 1, or the one set
    before)
range: The times it runs between, and the times `set_time` is held within (default none, or the one set
    before)
loop: At the end of the range, it starts again from its start rather than stopping (default true)
steps: Times it steps through one after the other, each held `hold` milliseconds of the page, in place of
    running at its speed: a series of irregular dates (photos of 1950, 2000, 2006…) shown each in turn, not
    years of nothing between them. Its range is from the first to the last unless one is given; `[]` runs at
    its speed again
hold: Milliseconds of the page each step is held (default 1500)

### `pause()`

Stops the map's clock where it is

### `is_playing(then=None)`

The map's clock runs (`play`): as a handle (`then=` gives it as plain data)

### `get_clock(then=None)`

How the map's clock runs (`play`, `set_clock`): its speed, its range, its looping, the steps it runs
through: as a handle (`then=` gives it as plain data)

### `set_clock(speed=unset, range=unset, loop=unset, steps=unset, hold=unset)`

Sets how the map's clock runs without starting or stopping it

speed: The map's milliseconds a millisecond of the page: 3600 an hour a second (default 1, or the one set
    before)
range: The times it runs between, and the times `set_time` is held within (default none, or the one set
    before)
loop: At the end of the range, it starts again from its start rather than stopping (default true)
steps: Times it steps through one after the other, each held `hold` milliseconds of the page, in place of
    running at its speed: a series of irregular dates (photos of 1950, 2000, 2006…) shown each in turn, not
    years of nothing between them. Its range is from the first to the last unless one is given; `[]` runs at
    its speed again
hold: Milliseconds of the page each step is held (default 1500)

### `set_sun(date=unset, clock=unset, azimuth=unset, altitude=unset, opacity=unset, night=unset)`

The sun casting shadows: the buildings, trees, models, 3D Tiles and the relief shade the ground and one
another, the walls turned away from it are in their own shade; the labels stay over them. The sun
stands where it is at `date` over the map's center (now by default), or at `azimuth` and `altitude`.
As it sets the night falls (`night` to set it by hand): the scene tinted in its blue, the windows of
the buildings and the streets of `vectors()` lit, the labels light on dark. The shadows cover the
ground around the view's center, fading out away from it, and cost two more depth passes of the solid
scene each frame. Undefined removes them

date: The time: the sun where it stands then over the map's center (default now, unless `azimuth` and
    `altitude`)
clock: The sun at the map's time (`set_time`), following it as it runs (`play`), rather than at `date`
azimuth: Degrees clockwise from north, with `altitude`: the sun placed by hand
altitude: Degrees above the horizon; at or under it, no shadows
opacity: How dark the shadows are, 0 to 1 (default 0.35)
night: How dark the night is, 0 to 1: the scene tinted in its blue, the windows of the buildings and the
    streets of `vectors()` lit, the labels light on dark. By default from the sun's altitude: falling from 6°
    above the horizon to 6° under it

### `set_clip_volume(volume)`

Cuts the 3D layers (models, 3D Tiles, extrusions, point clouds) by a volume, a box, a cylinder or a prism
on a polygon: what lies inside it, or outside it (`cut`), the faces the cut opens filled; with
`handles`, sized and moved with the pointer (`'clipvolume'` tells each change). Undefined removes it;
an object that is not a volume (no `shape`, a size missing) throws

### `set_viewshed(observers)`

Tints what can be seen from a point and what is hidden from it, within a range, all around or within a cone
(`direction`): the relief, extrusions, 3D Tiles and models hide what lies behind them. The relief
within the observers' ranges is loaded for them, finer near them, wherever the view is (an observer
off screen); the extrusions, 3D Tiles and models only as the map loaded them for its view. On a map
without any of them (no `terrain`, no buildings) nothing hides anything: the whole range is seen.
Several observers (16 at most): what any of them sees is seen, what is hidden from all those that
reach it is hidden, in the colors and opacity of the first. Undefined or none removes it; an observer
without a `position` as `[longitude, latitude]` or a color that is not a CSS color throws, the
viewshed left as it was

### `m.<any_method>(*args, then=None, **options)`

Any other method of isard's map (`GeoMap`), by its name in snake_case: `m.vector_tiles(style=...)`,
`m.set_sun(date=...)`, `m.add_flow(...)`. It answers the handle of what the method gives; `then=fn` gives
`fn` that as plain data once the page has answered

## Functions

### `prop(name, default=None)`

An option read from each feature's properties: `height=prop("hauteur", 6)`, `default` where a feature has none

### `js(code)`

A JavaScript expression run in the page, `isard` and `map` in its scope: a filter of style layers
(`js("(l) => l.type === 'fill-extrusion'")`), a callback

### `ref(path)`

One of isard's exports: `ref("isStreet")`, `ref("OPENFREEMAP_STYLES.liberty")`,
`ref("isard/geoplateforme:batiments3d")`

### `geoplateforme_wfs(type_name, bbox, count=50000, srs_name='EPSG:4326')`

The features of a Géoplateforme WFS layer within `bbox` (west, south, east, north, degrees), as a GeoDataFrame:
`geoplateforme_wfs("BDTOPO_V3:batiment", (2.41, 48.84, 2.43, 48.85))`. At most `count` features, asked for 5000 at
a time; `srs_name` the CRS of their coordinates (`"EPSG:2154"`: Lambert-93, the frame's `crs`). The type names
are those of its capabilities (BD TOPO, ADMIN EXPRESS…). Needs geopandas.

### `ogc_features(url, collection, bbox=None, filter=None, filter_lang='cql2-text', crs=None, properties=None, count=10000, page_size=1000)`

The features of a collection of an OGC API - Features service (`url` its landing page) as a GeoDataFrame:
`ogc_features("https://ogc-api.nrw.de/lika/v1", "verwaltungseinheit", filter="ueboname = 'Kleve'")`. `bbox` (west,
south, east, north, degrees) and `filter` (CQL2, Part 3) select them; `crs` (a URI, Part 2) the CRS of their
coordinates, the frame's `crs`. At most `count` features, the pages followed by their `next` links. Needs
geopandas.

### `to_geojson(data)`

A layer's data as GeoJSON: a dict as it is, a JSON string read, anything with `__geo_interface__` (a
GeoDataFrame, a GeoSeries, a shapely geometry) taken through it, a frame with a CRS first brought to WGS 84.

## Handles

An object of the page: what a call gave (a layer, a vector tile source, a marker), kept under its handle

### `get(name)`

A property of the object, as a handle: `model.get("storeys").at(0).load()`

### `set(name, value)`

Sets a property of the object: `m.js.set("hover_picking", {"layers": [layer]})`

### `value(then)`

The object as plain data (numbers, strings, lists and dicts, its functions left out), given to `then` once
the page has answered: `model.get("place").value(then=lambda place: print(place["elevation"]))`
