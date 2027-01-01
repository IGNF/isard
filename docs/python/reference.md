# Reference

<!-- Made by packages/python/scripts/reference.py from the package's docstrings: not to edit -->

The `isard-map` package (2.38.1): what it defines itself. Every other method of isard's map and of the objects it gives is called as [the whole API](./api) says, by its name in snake_case.

## `Map(center=(2.35, 46.6), zoom=5, pitch=0, bearing=0, min_zoom=unset, max_zoom=unset, max_pitch=unset, background=unset, orthographic=unset, sky=unset, atmosphere=unset, loading=unset, collisions=unset, projection=unset, terrain=unset, time=unset, sun=unset, body=unset, basemap=unset, hillshade=unset, quality=unset, target_frame_rate=unset, memory=unset, antialias=unset, interactive=unset, gestures=unset, aria_label=unset, preset=unset, assets_url=unset, webgpu_wasm_url=unset, points_wasm_url=unset, tiles3d_wasm_url=unset, vector_tiles_wasm_url=unset, grid_wasm_url=unset, glyphs=unset, workers=unset, worker_url=unset, attribution_control=unset, layers=unset, controls=unset, height='500px', **more)`

The map made with the options of `GeoMap.create` (its camera, its settings, what is set at creation only),
all of France when no camera is given; `height`: the map's in the notebook (CSS); `more`: another
option, in snake_case or camelCase

center: Longitude and latitude (degrees)
zoom: Zoom level
pitch: Degrees from straight down, 0 to the map's `max_pitch`
bearing: Degrees clockwise from north
min_zoom: Lowest zoom the camera goes down to (default 0)
max_zoom: Highest zoom the camera goes up to (default 22)
max_pitch: Highest pitch, degrees, up to 85 (default 70)
background: Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the
    Earth)
orthographic: Seen through parallel rays (an orthographic projection): a top view or a section without
    vanishing lines, at the scale the perspective has at the center (default false); on the plane only, the
    globe in perspective
sky: Space behind the globe: stars and atmosphere halo, fading out as the globe turns flat (default true)
atmosphere: Sky over the plane, seen when the camera is tilted towards the horizon, and the fog the ground
    fades into (`MapLibre`'s `set_sky`); default none: the background color; undefined removes them
loading: How tiles load and show (`LoadingMode`, default 'immediate')
collisions: What the camera does not go through (`Collisions`), the defaults for what is left out: the relief,
    2 m above it (`{}`)
projection: The globe, Web Mercator's plane (`'mercator'`) or a projected CRS's (`'EPSG:2154'`…), default
    'globe'
terrain: Relief under the basemap: true for the body's terrain model (on the Earth the worldwide Terrain
    Tiles, NASA's on the Moon and Mars), one of the Earth's models by name (`'ign'`: France, RGE ALTI), its
    options, or false (undefined) for none; on another body, its options with a `url`. Network layers are
    draped on it
time: The map's time: what the layers that follow it show (rasters by `{time}`, features and 3D Tiles by their
    dates, winds and the sun with `clock`), held within the clock's range when it has one; a `'time'` event
sun: The sun casting shadows: the buildings, trees, models, 3D Tiles and the relief shade the ground and one
    another, the walls turned away from it are in their own shade; the labels stay over them. The sun stands
    where it is at `date` over the map's center (now by default), or at `azimuth` and `altitude`. As it sets
    the night falls (`night` to set it by hand): the scene tinted in its blue, the windows of the buildings
    and the streets of `vectors()` lit, the labels light on dark. The shadows cover the ground around the
    view's center, fading out away from it, and cost two more depth passes of the solid scene each frame.
    Undefined removes them
body: The body the map is drawn on (default 'earth'); set at creation
basemap: The basemap (default 'osm-positron'; 'none' off the Earth)
hillshade: Opacity of the IGN hillshade over the basemap (France, Géoplateforme), 0 for none (default 0)
quality: What the map draws less of on a device that cannot keep up (`set_quality`): `'high'` (the default)
    all of it; `'medium'` at most 1.5 device pixels a CSS pixel, the 3D Tiles coarser far away; `'low'` one
    device pixel a CSS pixel, no sun's shadows, the 3D Tiles coarser still; `'auto'` high, less while the
    frames of a move are slow (a weak device, a GPU busy with another application): its pixels first, the
    still map sharp again, then the levels (`'quality'` event); more again once they are fast
target_frame_rate: The frames a second the map draws at most, as Cesium's (`set_target_frame_rate`); none by
    default: the display's rate. A map that keeps moving (models along their paths, a flow, the clock playing)
    at 30 does half the GPU's work of 60, for a laptop on battery or a phone that heats; the clock, flows and
    models' clips step in the frames drawn only. Drawn on the display's refreshes that fall on its beat: on a
    60 Hz display, 45 draws every other refresh at times
memory: The GPU memory, megabytes, the layers' tiles (3D Tiles, point clouds, vector tiles) and the rasters'
    tiles may hold all together: past it the tiles drawn least recently are unloaded, whichever their layer,
    the vector tiles (those of the view) kept (`GeoMap.memory`). `'auto'` (the default): 256 on a touch screen
    (a phone, a tablet: iOS closes a page past about a gigabyte, the page's workers included), 1024 elsewhere.
    Set at creation
antialias: Multisampled antialiasing of the canvas (default true): the edges of the buildings, 3D Tiles and
    models smooth. False draws each pixel once (lines and halos antialias themselves): wide translucent
    layers, a network's halo over a region, cost up to four times less on an integrated GPU (MapLibre's
    default). Set at creation
interactive: Mouse, touch and keyboard controls (default true): false for none, whatever `gestures` says
gestures: Which gestures move the camera and how fast (`Gestures`; default all, at their speeds);
    `set_gestures` changes them
aria_label: Accessible name of the map, read by screen readers (default 'Map')
preset: A preset of map options (`IGN_PRESETS`: `'ign'`, `'ign-3d'`, `'ign-ortho-3d'`), the other options over
    it
assets_url: The folder isard's files are served from: every `isard_*_bg.wasm` of the package's `dist`, and its
    worker, `decoder.worker.js`. One option for a bundler that moves them, the `…Url` options below for each
    one. `isard/vite` sets it for the whole page; default next to the module
webgpu_wasm_url: Where to load the engine on WebGPU from (`isard_webgpu_bg.wasm`), when a bundler does not
    resolve the default URL
points_wasm_url: Where the decoding workers load the point cloud module from (`isard_points_bg.wasm`, the LAZ
    decoder of COPC), when a bundler does not resolve the default URL. Loaded with the first point cloud only
tiles3d_wasm_url: Where the decoding workers (or the page, without workers) load the 3D Tiles module from
    (`isard_tiles3d_bg.wasm`: a tile's content or a model's file decoded for the GPU), when a bundler does not
    resolve the default URL. Loaded with the first tile or model
vector_tiles_wasm_url: Where the workers load the vector tiles module from (`isard_vector_tiles_bg.wasm`: the
    vector tiles read, and those drawn as geometry, `vectorTiles().vectors()`, made ready for the GPU off the
    main thread), when a bundler does not resolve the default URL. Loaded with the first vector tile; without
    it, no vector tile is read. The archives module (`isard_archives_bg.wasm`: the tiles of `pmtiles://` and
    `mbtiles://` files) and the NITF module (`isard_nitf_bg.wasm`: a NITF file's images) are loaded from
    beside it
grid_wasm_url: Where the workers load the grid module from (`isard_grid_bg.wasm`: GRIB2 and NetCDF files read
    by `map.readGrids`), when a bundler does not resolve the default URL. Loaded with the first file
glyphs: Glyphs of the symbol layers: a URL with `{fontstack}` and `{range}` (MapLibre's glyph format; default
    OpenFreeMap's fonts, Noto Sans). A vector basemap's labels take the glyphs of its style
workers: Workers decoding 3D Tiles and the model layers' files off the main thread: a count, or false to
    decode on the main thread (default: cores - 1, 1 to 4; without workers a model's file is decoded by the
    same jobs in the page, loaded with the first model). False (or 0) also decodes the PNG relief and
    reprojects the equirectangular rasters on the main thread, else done by the vector tiles' workers. Vector
    tiles are read by a worker whatever is given here: a page whose security policy forbids workers shows none
worker_url: Where to load the decoding worker from, when a bundler does not resolve the default URL
attribution_control: Credits at the bottom right: false for none, or its options (default true: the credits of
    the basemap, hillshade and relief in use, compact on maps narrower than 640 px)
layers: The layers added once the map is made, in this order, each by its type and the options of its `add…`
    method as `map.load` takes it (`{ type: 'raster', url }`, `{ type: 'lines', data, color }`, `{ type:
    'pmtiles', url }`…): the map's description in one object. A feature layer's `data` may be the URL of a
    GeoJSON file, downloaded first. `create` resolves with them added, one that cannot be left out and told by
    the `error` event; each layer's `ready`, once it is drawn. An `id` keeps a layer across `map.setSpec`
controls: The controls put in the map's corners once it is made, each by its type and the options of its
    class: `{ type: 'navigation', position: 'top-right', visualizePitch: true }`, `'scale'`, `'search'`,
    `'coordinates'`, `'minimap'`, `'time'`, `'attribution'` (one listed takes the place of
    `attribution_control`'s)

| Trait | |
|---|---|
| `options` | The map's options at its creation (`GeoMapOptions` of isard, in camelCase): set by the constructor |
| `layers` | The map's layers, the last on top: `map.add`'s options with an `id` (set them with `add_…`, `remove`) |
| `camera` | Where the map stopped last (read only): `center`, `zoom`, `pitch`, `bearing` |
| `height` | The height of the map in the notebook (CSS) |

### `add(type, data=None, id=None, **settings)`

Adds a layer of a kind of `map.add` (`'circles'`, `'lines'`, `'fills'`, `'extrusions'`, `'tiles3d'`,
`'models'`…) with its options; its id, given or made, is returned. A layer of the same id is replaced.
With `data` the page holds (a handle), or an option that names one of its objects (`before=layer`,
`drape={"raster": layer}`, a `ref`), the layer itself is returned, which has no id.

### `set_data(id, data)`

A layer's data, given anew (the layer kept, its data set in place); a `KeyError` for an id not on the map

### `remove(id)`

Takes a layer away; a `KeyError` for an id not on the map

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

color: CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, a name (`red`) (default `#000`)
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
altitude_reference: Lines in space: each point at its third coordinate, metres above the ground (`'ground'`),
    the sea (`'sea'`) or the ellipsoid (`'ellipsoid'`), 0 for a point without one; hidden by what stands in
    front of them (a measure from a roof to the street, a flight path, a cable). Without it, the lines lie on
    the ground (their third coordinates left out)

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
        placement: `'point'` (default): horizontal text; `'line'`: along the line at its middle, read left to right,
            lying on the ground in a tilted view (a text without an icon)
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
        text_optional: Its icon shown without it where the text does not fit (default false)
        icon: An image of the map (`map.addImage`); empty: none (default)
        icon_size: Scale of the image, or zoom stops (default 1)
        icon_anchor: Side of the icon at the anchor (default `'center'`)
        icon_offset: Shift, CSS pixels at size 1 (default [0, 0])
        icon_rotate: Degrees, clockwise (default 0)
        icon_rotation_alignment: `'viewport'`: facing the screen; `'map'`: turning with the map, along its line when
            placed on one; `'auto'` (default): `'map'` with the `'line'` placement
        icon_overlap: As `overlap`, for the icon (default false)
        icon_optional: The text shown without it where the icon does not fit (default false)
        icon_text_fit: Stretched around its text: its width, its height, both (a road shield; `'none'` by default)
        icon_text_fit_padding: Room around the text of a fitted icon: top, right, bottom, left (CSS pixels, default 0)
        icon_color: Color of a signed distance field image (default black)
        icon_opacity: 0 to 1 (default 1)
        

### `add_volumes(data, opacity=unset, color=unset, floor=unset, ceiling=unset, floor_reference=unset, ceiling_reference=unset, radius=unset, width=unset, outline_color=unset, outline_width=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, **more)`

Volumes between a floor and a ceiling (airspace and safety areas, corridors, range rings): polygons as they
are, points as circles of a `radius`, lines as corridors of a `width`, each between its feature's
floor and ceiling (metres above the ground, the sea or the ellipsoid; flight levels through
`flight_level`), drawn translucent, hidden by the relief where it stands before them, picked; a point
or a track tested against them (`at`, `along`)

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

### `add_flow(options=unset, fields=unset, time=unset, clock=unset, particles=unset, trail=unset, playing=unset, visible=unset, colors=unset, width=unset, opacity=unset, height=unset, speed=unset, density=unset, then=None, **more)`

Particles carried by a field of velocities (a wind's, a current's east and north components on a grid of
longitudes and latitudes, m/s), their trails drawn on the globe and the relief, animated and colored
by speed: wind maps, currents. Its fields are a model's hours, the one shown at its time the mix of
the two around it: its handle (`then=` gives it as plain data)

fields: Its fields at their times, on one grid (a model's hours: `wind_fields`), or a field alone
time: The time the fields are mixed at (default the first one's)
clock: The fields mixed at the map's time (`GeoMap.setTime`, `play`), following it, rather than at `time`
particles: Particles moving, rounded up to a multiple of 4096 (default 16384)
trail: Positions of a trail, one each 60th of a second (default 24): longer trails, more to draw
playing: Moving from the start (default true); `set_playing` and `step` after
visible: Shown (default true); `set_visible` after
colors: The colors of the speeds (m/s), linear between them, up to 8 (default from calm blue to storm red)
width: Width of a trail, CSS pixels (default 1.5)
opacity: 0 to 1 (default 0.9)
height: Metres over the ground (default 0)
speed: Speed on screen: pixels a second for 10 m/s, whatever the zoom (default 60)
density: Particles moving for each 100 × 100 CSS pixels of the view, the screen as dense at any zoom (default
    60; at most `particles`)

### `add_ground(options=unset, code=unset, anchor=unset, bounds=unset, textures=unset, uniforms=unset, visible=unset, then=None, **more)`

The application's fragment shader run over the ground, draped on the relief (water depth, heat maps…: see
`GroundOptions`); under `before` if given: its handle (`then=` gives it as plain data)

code: WGSL defining `fn ground(offset: vec2f) -> vec4f`: the color of the ground (premultiplied alpha, 0 for
    nothing) at `offset`, the Mercator offset of the pixel from `anchor` (times `ISARD_CIRCUMFERENCE`: metres
    of EPSG:3857), in 32 bits: exact to the millimetre within some 15 km of the anchor, to 3 cm at 500 km. Its
    uniforms (`uniforms`) are read as `u.<name>`, its textures (`textures`) by their names; also there:
    `isard.zoom`, `isard.pixel_ratio`. Derivatives (`fwidth`, `texture_sample`) before any branch that depends
    on the pixel (WGSL's uniformity)
anchor: Where the offsets are taken from
bounds: Box it shows in, `[west, south, east, north]` (default the world): only the ground there is drawn
    again
textures: The textures the code reads, by their names in it: `set_texture` creates or replaces one
uniforms: Declared once, with their types: `set_uniform` changes their values
visible: Shown (default true); `set_visible` after

### `add_models(options=unset, url=unset, built_in=unset, colors=unset, data=unset, images=unset, format=unset, web_ifc=unset, altitude_reference=unset, instances=unset, storeys=unset, glow=unset, highlight=unset, drape=unset, animation=unset, visible=unset, then=None, **more)`

A model (glTF, COLLADA, IFC) drawn at positions, in one instanced draw; `pick_feature` gives the feature's
index (an IFC model's element, with its properties): its handle (`then=` gives it as plain data)

url: URL of the model's file: a glTF binary (`.glb`: meshes, textures, Draco, meshopt, KTX2, as in 3D Tiles),
    a COLLADA document (`.dae`, `format: 'collada'`) with its textures next to it, or an IFC file (`.ifc`,
    `format: 'ifc'`); or its bytes (`data`)
built_in: A model isard makes, in place of a file: a broadleaved tree or a conifer, about 10 and 11 metres
    high (`'broadleaved'`, `'conifer'`; `'broadleaved-far'`, `'conifer-far'` simplified, for thousands far
    away), a street lamp (`'lamp'`, its head from 4.6 metres up), a bus shelter, a waste basket, a post box, a
    Wallace fountain, bicycle racks, a bench (`'shelter'`, `'bin'`, `'postbox'`, `'fountain'`, `'rack'`,
    `'bench'`); low-poly and flat-shaded, as the basemap's trees, lamps and furniture
colors: A built-in tree's colors in place of its own (sRGB, RGBA from 0 to 1): its trunk's, its crown's
data: The bytes of the file, in place of a URL (a COLLADA document's textures then given by `images`)
images: With `data` in `format: 'collada'`, the bytes of its textures by their paths as the document writes
    them (a texture not given leaves its material its color)
format: The file's format: `'glb'` (the default), `'collada'` (SketchUp's, Blender's, the BIM tools' exports:
    their meshes in metres, their up axis turned, their materials' colors, transparencies and textures;
    lights, cameras, animations and skins left out) or `'ifc'` (the BIM tools' own: Revit, ArchiCAD, Tekla,
    Allplan, Bonsai; its geometry meshed by web-ifc in the decoding workers, on the web only; its storeys,
    elements, properties and place read by isard: `get_ifc`, `storeys`, its elements picked with their
    properties)
web_ifc: With `format: 'ifc'`, the folder of web-ifc's `web-ifc-api.js` and `web-ifc.wasm` (ending with `/`;
    default jsDelivr's web-ifc 0.0.78): self-hosted for offline or locked-down networks (`set_allowed_origins`
    checks it)
altitude_reference: What the altitudes are above: `'ground'` (the relief, the default), `'sea'` (the geoid,
    where the relief draws the sea level) or `'ellipsoid'`
instances: Where and how each instance stands (`set_instances`): or their numbers packed, seven each
    (longitude, latitude, altitude, heading, pitch, roll, scale), as the layers placing thousands of trees
    send them. None: one where the file places it (an IFC file's place: its heading, its elevation above the
    sea, or on the ground with `altitudeReference: 'ground'`)
storeys: An IFC model's storeys shown from the lowest up to this one (`set_storeys`); none: all
glow: Its glow at night (`set_glow`)
highlight: A feature highlighted (`set_highlight`)
drape: A raster layer draped on the faces looking up (`set_drape`): an ortho on the roofs of a city's models
animation: A clip of its animations played (`set_animation`); none: the model at rest
visible: Shown (default true); `set_visible` after

### `add_network(options=unset, nodes=unset, edges=unset, lines=unset, costs=unset, edge_widths=unset, visible=unset, width=unset, max=unset, contour=unset, opacity=unset, halo=unset, halo_opacity=unset, ramp=unset, unreached_color=unset, fade=unset, then=None, **more)`

Line network colored by a value per node (travel time, water depth…); `set_values` recolors it in one
texture upload: its handle (`then=` gives it as plain data)

nodes: Node coordinates in degrees: lon0, lat0, lon1, lat1…
edges: Edges as node index pairs: a0, b0, a1, b1…
lines: Line of each edge, from A to B: the points of edge e are `points[start[e] .. start[e + 1]]` (lon, lat
    pairs, counted in points); with fewer than two points an edge is straight. Default: all straight
costs: Per edge, the cost of travelling it from A to B then from B to A, in value units (Infinity: closed that
    way; closed both ways: not drawn). A point along an edge then takes the quickest way there, min(value(A) +
    cost from A, value(B) + cost from B), as a travel time does. Without costs, values are interpolated along
    the edges
edge_widths: Width factor of each edge (default 1): rail lines wider than streets
visible: Shown (default true); `set_visible` after
width: Line width, CSS pixels, or zoom stops `[[zoom, width], …]` (default 2)
max: Values above are drawn as unreached (default 1800)
contour: Darker line every `contour` value units, 0 for none (default 0)
opacity: Opacity of the lines, 0 to 1 (default 1)
halo: Width of the halo drawn under the lines, CSS pixels or zoom stops, 0 for none (default 0): wide and
    faint, the reached streets add up into a heat map that fills the blocks
halo_opacity: Opacity of the halo at the middle of a line, fading quadratically to its sides (default 0.11)
ramp: Colors from 0 to `max`: `[[fraction of max, color], …]` (default green to red)
unreached_color: Color of the parts beyond `max` or unreached (default `rgba(140, 140, 140, 0.25)`)
fade: Share of `max` over which the colors fade out before it, 0 to 1 (default 0)

### `add_panoramas(options=unset, url=unset, orientations_url=unset, calibration_url=unset, crs=unset, geoid=unset, photos=unset, background_distance=unset, opacity=unset, visible=unset, then=None, **more)`

Street-level panoramas projected onto the scene around the panorama shown: the oriented images of a
vehicle's cameras around each of its positions (Stereopolis, the iTowns immersive examples: `url`,
`orientations_url`, `calibration_url`), or 360° photos (`photos`, Panoramax's). Their files are read
once added (`ready`), none shown until `show`, which projects one onto the scene around it, or
`enter`, the walk from panorama to panorama at street level: its handle (`then=` gives it as plain
data)

url: URL of an image: `{cameraId}` and `{panoId}` replaced by a camera's id and a panorama's
orientations_url: GeoJSON points: each panorama's position, and its `id`, `heading`, `pitch`, `roll` (degrees,
    in the CRS's grid) in properties
calibration_url: JSON array of the cameras: `id`, `rotation` (row-major), `position`, `projection`, `size`,
    `distortion`
crs: CRS of the positions (default the GeoJSON's `crs` member, else `EPSG:2154`)
geoid: Altitudes above the geoid (NGF-IGN69; IGN78 in Corsica), raised by the French geoid onto the IGN relief
    (default true in Lambert-93)
photos: 360° photos instead, in the order of their walk: one equirectangular image each, where it was taken
    and the way its middle faces
background_distance: Radius of the sphere around the panorama its images are a backdrop on, metres (default
    1000)
opacity: 0 to 1 (default 1)
visible: Shown (default true); `set_visible` after

### `add_point_cloud(options=unset, url=unset, files=unset, min_zoom=unset, crs=unset, geoid=unset, vertical_scale=unset, vertical_offset=unset, requests_per_second=unset, visible=unset, color_by=unset, point_size=unset, max_point_size=unset, size_mode=unset, shape=unset, edl=unset, classifications=unset, elevation_range=unset, elevation_ramp=unset, intensity_range=unset, max_screen_space_error=unset, point_budget=unset, then=None, **more)`

A point cloud: a COPC file (LAZ 1.4 with an octree, read by HTTP range requests, as the IGN distributes
`LiDAR HD`), many of them (a survey cut in tiles, opened as the camera moves: `files`, or a Virtual
Point Cloud listing them, `.vpc`), an EPT or a Potree (1.x, 2.0). `pick_feature` gives a point's
attributes. A 3D Tiles point cloud (`.pnts`, glTF points) is a 3D Tiles layer: `add_tiles3d`: its
handle (`then=` gives it as plain data)

url: A COPC file (`.copc.laz`), an EPT (its `ept.json`: its nodes' LAZ files beside it), a Potree 2.0 (its
    `metadata.json`, `hierarchy.bin` and `octree.bin` beside it), a Potree 1.x (its `cloud.js`), a Virtual
    Point Cloud of COPC files (`.vpc`: its files in view opened as with `files`); relative to the page; or
    `files`. A 3D Tiles `tileset.json` is refused: `add_tiles3d` draws its points
files: A COPC point cloud cut in tiles (the IGN's `LiDAR HD`: `lidarHd()`, a VPC: `vpc_files`, or the page's
    own): each file in view opened once its footprint counts on screen, as a node of the cloud's tree, all
    traversed as one (one point budget, one rate of requests)
min_zoom: With a `files` function: the zoom of the cells it is asked for (default 14)
crs: The CRS of a COPC file without a WKT, or whose CRS is not built in (`proj4('EPSG:2992')`); else the one
    its WKT's EPSG code names, registered (`register_crs`) or built in
geoid: Its altitudes are above the geoid (NGF-IGN69; IGN78 in Corsica), raised by the French geoid's height;
    default for Lambert-93 and the CC zones, unless the file says them above the ellipsoid
vertical_scale: Metres of a unit of z; default the vertical unit of the WKT (a US survey foot…), else that of
    x and y
vertical_offset: Metres added to its altitudes where it stands (after `vertical_scale` and the geoid; default
    0): a scan not georeferenced set on the ground, its floor's altitude taken away (`-2.5` for a floor at 2.5
    m). Its colors by altitude (`elevation_range`) and `info()`'s altitudes stay the file's
requests_per_second: Requests a second at most: 8 by default for the Géoplateforme (data.geopf.fr allows 10)
    and a cloud cut in tiles, no limit elsewhere
visible: Shown (default true); `set_visible` after
color_by: By RGB (files with colors), class (the ASPRS palette, `classifications`), altitude (`elevation_ramp`
    over `elevation_range`) or intensity (grey over `intensity_range`). Default: RGB when the file has colors,
    else class
point_size: CSS pixels: the size of the points, or the smallest with `sizeMode: 'adaptive'` (default 2)
max_point_size: CSS pixels: the largest adaptive size (default 4)
size_mode: `'adaptive'` (default): the spacing of the points of the finest level drawn there, at their
    distance (the nearer, the larger, no gap); `'fixed'`: `point_size` everywhere
shape: `'circle'` (default) or `'square'`
edl: Eye-Dome Lighting: points shaded by the depth of their neighbours on screen, their relief read without
    normals nor colors (default false; `strength` 1, `radius` 1.4 CSS pixels)
classifications: Colors and visibility by class code, over the defaults (ASPRS, and IGN's `LiDAR HD` classes
    64 to 67; the noise 7 and 18 and the artefacts 65 hidden): `{ 2: { color: '#a0522d' }, 66: { visible:
    false } }`
elevation_range: Altitudes (metres, the file's vertical datum) mapped onto the ramp; default the file's lowest
    and highest
elevation_ramp: Colors from the lowest altitude to the highest: blue, green, yellow, orange, red by default
intensity_range: Intensities mapped from black to white; default the bulk of the first node's (2nd to 98th
    percentile)
max_screen_space_error: CSS pixels: a node is refined while the spacing of its points covers more on screen
    (default 1.5; lower is finer and heavier)
point_budget: Points drawn at most, the nearest and the coarsest first (default 3 000 000)

### `add_projected_image(options=unset, image=unset, camera=unset, opacity=unset, visible=unset, then=None, **more)`

Throws a photo onto the scene from the camera that took it, as it saw it (an oblique aerial photo, a
terrestrial one, a historical survey over today's model): on the relief, the 3D Tiles, the extrusions
and the models within its angles of view and its range, hidden where it does not see, as a video from
a camera (`add_video`). Several are laid in the order added, the last over the others. Shown once the
photo is read (shrunk to 8192 pixels a side at most): its handle (`then=` gives it as plain data)

image: The photo: a URL (from another origin, it must allow it: CORS), an image of the page, a file or an
    image bitmap
camera: The camera that took it: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden
    where it does not see
opacity: 0 to 1 (default 1)
visible: Shown (default true); `set_visible` after

### `add_raster(options=unset, url=unset, ramp=unset, crs=unset, grid=unset, corners=unset, min_zoom=unset, max_zoom=unset, opacity=unset, saturation=unset, size=unset, loader=unset, blank_tiles=unset, attribution=unset, ground=unset, mask=unset, time=unset, visible=unset, then=None, **more)`

Raster tiles (basemaps, overlays): Web Mercator tiles of a URL, or reprojected from another `grid`
(longitudes and latitudes, Lambert-93, UTM…), a Cloud-Optimized GeoTIFF, a PMTiles archive or an
MBTiles file, or tiles the application draws (`loader`): its handle (`then=` gives it as plain data)

url: Tile URL with {z}, {x} and {y} (256 px tiles), `{bbox}` (a WMS `GetMap` in EPSG:3857) or `{time}`
    (`time`), a Cloud-Optimized GeoTIFF (`.tif`, `.tiff`: its overviews chosen by the view, its tiles read by
    range requests and reprojected from its CRS), a PMTiles archive (`pmtiles://…`) or an MBTiles file
    (`mbtiles://…`); unused with a `loader`
ramp: The colors of a COG of one sample (elevations, a simulation's values): `[[value, color], …]` in its
    units (default grey between the least and greatest values of its coarsest overview; bytes grey as they
    are)
crs: The CRS of a COG whose CRS is not built in, or of a `grid` whose CRS is not a name (`proj4('EPSG:2056')`,
    or a name registered; default the grid's)
grid: Tile grid of `url` (default 'mercator'); with 'equirectangular', `min_zoom` and `max_zoom` are levels of
    that grid; with a `TileMatrixSet`, they are map zooms, by default those its matrices span
corners: For a `grid` known by its corners alone (an image without a CRS, as a NITF image's): the longitudes
    and latitudes of the corners of the grid's unit square (x from 0 to 1 across, y from 0 to -1 down), top
    left, top right, bottom right then bottom left, the points between them placed bilinearly: the four
    corners of MapLibre's image source (`coordinates`), flattened into eight numbers. The grid's `crs` is then
    not read
min_zoom: Shallowest zoom of its tiles (default 0)
max_zoom: Deepest zoom of its tiles (default 19): a deeper view shows these stretched
opacity: 1 by default
saturation: 0 = greyscale, 1 = original colors (the default)
size: Side of the tiles' textures, pixels (default 256): more for sharper tiles drawn by a `loader`
loader: Draws each tile instead of fetching `url`: an image of `size` × `size`, null for nothing there; a
    rejection is retried like a network error
blank_tiles: The server's blank tiles: answers of 200 for a place without data (white images past an
    orthophoto's border), each its byte length and the FNV-1a 64 of its bytes in hexadecimal; such an answer
    counts as no tile (as a 404), the coarser tile standing in. Only a body of one of these lengths is hashed
attribution: Credits of the tiles, HTML: shown by the attribution control while the layer is on the map
ground: Drawn on the ground (default true); false: only on the 3D layers it is draped on
    (`Tiles3dOptions.drape`), its tiles still loaded as the ground's would be: a solar potential on the roofs
    only
mask: Shown within polygons only, or outside them: on the ground and on what it is draped on (`set_mask`;
    default everywhere)
time: Follows the map's time (`set_time`, `play`): `{time}` in `url` replaced by the time it shows, its tiles
    of the time before drawn until those of the new one replace them
visible: Shown (default true); `set_visible` after

### `add_shader_layer(options=unset, code=unset, anchor=unset, altitude=unset, attributes=unset, indices=unset, vertices=unset, instances=unset, topology=unset, blend=unset, solid=unset, cull=unset, pickable=unset, uniforms=unset, textures=unset, visible=unset, then=None, **more)`

The page's geometry drawn with its own WGSL among the layers (see `ShaderLayerOptions`); under `before` if
given: its handle (`then=` gives it as plain data)

code: WGSL defining `@vertex fn vertex(v: Vertex) -> …` and `@fragment fn fragment(…) -> @location(0) vec4f`.
    Before it come:  - `struct Vertex`: the `attributes` by their names, in their order, then `vertex_index`
    and `instance_index`; - `isard_clip(p: vec3f) -> vec4f`: the clip position of a point of the frame at
    `anchor` (metres east, north,   up), exact at any zoom, in the view drawn (the camera's, or the sun's for
    the shadows of a `solid` layer);   `isard.size` the canvas (device pixels), `isard.time` (seconds),
    `isard.pixel_ratio`, `isard.zoom`; - `isard_color(color: vec4f, feature: u32) -> vec4f`: what `fragment`
    returns, the color (alpha not   premultiplied), or in the picking pass its feature's (a hit's `index`); -
    the `uniforms` (`u.<name>`) and `textures` (globals by their names, `isard_linear` and `isard_nearest`) as
    a   ground layer's; the view's WGSL (`view`).  Names starting with `isard_` are the engine's. Errors are
    reported in the console and the layer left out.
anchor: The origin of the local frame
altitude: Its altitude, metres above the ellipsoid as the relief is drawn (times its exaggeration; default 0)
attributes: The vertices' attributes (8 at most)
indices: The vertices of each primitive by their index; none: in their order
vertices: Vertices drawn when no attribute or index gives them (made in `vertex` from `vertex_index`)
instances: Instances drawn (default as many as the instanced attributes hold, else one)
topology: Default `'triangles'`
blend: Over what is behind by their alpha (`'alpha'`, the default), added to it (`'additive'`), or replacing
    it (`'opaque'`)
solid: Solid: hides what is drawn after it, casts the sun's shadows, hides the labels behind it, stands under
    the pointer (`surface_at`) and in the viewshed (default: opaque only). Always hidden by what stands before
    it
cull: Its back faces left out: the triangles clockwise on screen (default false)
pickable: Picked (`pick_feature`, the hover), as its feature `isard_color` gives (default false)
uniforms: Declared once, with their types: `set_uniform` changes their values
textures: The textures the code reads, by their names in it: `set_texture` creates or replaces one
visible: Shown (default true); `set_visible` after

### `add_street_wind(options=unset, style_url=unset, layers=unset, wind=unset, size=unset, cell=unset, iterations=unset, min_zoom=unset, particles=unset, trail=unset, playing=unset, colors=unset, width=unset, opacity=unset, height=unset, speed=unset, density=unset, visible=unset, then=None, **more)`

The wind through a city's streets around the view, as particles at street level between the buildings of a
vector basemap: the air goes round the blocks and faster through the narrow streets (a potential flow
round the buildings' footprints, without wake). The square of streets around the view is solved on a
decoding worker from street level (`min_zoom`) and again once the view leaves its middle; a new wind
far away (`set_wind`) turns the flow at once, nothing solved again. `ready` resolves once the first
square is shown: its handle (`then=` gives it as plain data)

style_url: The URL of the basemap's MapLibre style (`OPENFREEMAP_STYLES.liberty`): its first vector source
    holds the buildings, read at its deepest level
layers: The tiles' layers holding the buildings (default `['building', 'bati_surf']`: OpenMapTiles', the
    IGN's)
wind: The wind far away, `[u, v]`: m/s towards the east and towards the north (default `[3, 2]`)
size: Side of the square solved around the view, metres (default 1200)
cell: Side of a cell of its grid, metres (default 4): smaller, the narrow streets better seen, longer to solve
iterations: The solver's sweeps (default 300)
min_zoom: No wind below this zoom (default 15, street level)
particles: Particles moving, rounded up to a multiple of 4096 (default 16384)
trail: Positions of a trail, one each 60th of a second (default 24): longer trails, more to draw
playing: Moving from the start (default true); `set_playing` and `step` after
colors: The colors of the speeds (m/s), linear between them, up to 8 (default from calm blue to storm red)
width: Width of a trail, CSS pixels (default 1.5)
opacity: 0 to 1 (default 0.9)
height: Metres over the ground (default 3)
speed: Speed on screen: pixels a second for 10 m/s, whatever the zoom (default 60)
density: Particles moving for each 100 × 100 CSS pixels of the view, the screen as dense at any zoom (default
    60; at most `particles`)
visible: Shown (default true); `set_visible` after

### `add_tiles3d(url, geoid=unset, facades=unset, compress_textures=unset, drape=unset, visible=unset, max_screen_space_error=unset, opacity=unset, point_size=unset, color=unset, feature_color=unset, time=unset, **more)`

Textured meshes in 3D Tiles (photogrammetry, buildings), drawn with depth over the basemap

url: URL of a `tileset.json` (3D Tiles 1.0 b3dm, i3dm, cmpt and pnts, 1.1 glb meshes and points, external
    tilesets), relative to the page
geoid: Its heights are altitudes above the geoid (NGF-IGN69; IGN78 in Corsica), as the IGN's Bâtiments 3D,
    rather than above the ellipsoid (3D Tiles as specified): each tile raised by the French geoid, onto the
    IGN relief (default false)
facades: The walls of its untextured meshes show windows: glass by day, some lit at night (`set_facades`;
    default false)
compress_textures: Its opaque JPEG and PNG textures (a photomesh's) compressed for the GPU in the decoding
    workers, BC1 or else ETC1: an eighth of their memory, a slight loss (default true; false keeps them RGBA8,
    exactly as decoded)
drape: A raster layer draped on its meshes (`set_drape`): an ortho or a solar potential on the roofs
visible: Shown (default true); `set_visible` after
max_screen_space_error: Screen-space error (CSS pixels) above which a tile is refined: 16 by default, lower is
    finer and heavier
opacity: Opacity of the layer, 0 to 1 (default 1)
point_size: Size of the points of point cloud tiles (`.pnts`, glTF points), CSS pixels: 2 by default
color: A CSS color multiplying the textures of the meshes, the color of the untextured ones (buildings without
    textures are light grey without it); none by default
feature_color: Each feature's color from its properties (a building's height, its use: a thematic map), in
    place of `color`: a CSS color, or undefined for the layer's. Asked once for each feature of a tile, when
    the tile is first drawn, and again for every tile when it changes: the same function kept from one change
    of the style to the next
time: Its features shown at the map's time only, by the dates of their properties (default all, whatever the
    time): the buildings of a city as it grew

### `add_splats(options=unset, url=unset, position=unset, heading=unset, scale=unset, up=unset, radius=unset, opacity=unset, visible=unset, then=None, **more)`

Gaussian splats of one file (a SOG), placed by hand (see `SplatsOptions`): a scene captured in its own axes
set at a position on the globe, turned and scaled; drawn as the splats of 3D Tiles are, blended over
the scene; under `before` if given. A layer of one tile, the file its content and the placement its
transform (`city::splats`): its handle (`then=` gives it as plain data)

url: URL of the file: SOG (`.sog`, versions 2 and 3)
position: Where the scene's origin stands: longitude, latitude (degrees), height over the ellipsoid (metres, 0
    if left out)
heading: Degrees the scene's x axis is turned by, clockwise as a compass turns (0: x east, 90: x south)
scale: Metres a unit of the scene (1 by default)
up: The scene's up axis: `'y'` (glTF's, PlayCanvas's: the default), `'-y'` (the 3DGS trainers' and COLMAP's, y
    down) or `'z'`
radius: The radius of the scene in its units, for the camera to know when it is in view (100 by default)
opacity: 0 to 1
visible: Shown (default true); `set_visible` after

### `add_video(options=unset, video=unset, camera=unset, corners=unset, klv=unset, opacity=unset, visible=unset, then=None, **more)`

A video in the scene. From a `camera`, thrown onto the scene as it saw it (a street camera's stream on the
buildings it sees, a drone's video on the relief, each frame from its camera of the video's KLV
metadata: `klv`): on the relief, the 3D Tiles, the extrusions and the models within its angles of view
and its range, hidden where it does not see: the relief within its range is loaded for it, wherever
the view is (a camera off screen); the extrusions, 3D Tiles and models hide only as the map loaded
them for its view. On `corners`, laid on a quad in space (a screen, a façade), hidden behind what
stands before it. Its frames are copied as they come; its `element` is played, paused and sought as
any video: its handle (`then=` gives it as plain data)

video: The video: an element of the page (its source a file, an HLS or WebRTC stream), or a URL played muted
    and looping. From another origin, it must allow it (CORS)
camera: The camera it is thrown from: on the relief, the 3D Tiles, the extrusions and the models it sees,
    hidden where it does not see
corners: The quad it is laid on, hidden behind what stands before it
klv: Its metadata (MISB ST 0601), each frame thrown from the camera it was taken from as the video plays: the
    video's own MPEG-TS file or a stream of KLV packets: a URL, or their bytes
opacity: 0 to 1 (default 1)
visible: Shown (default true); `set_visible` after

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
speed: Average speed when `duration` is not given, as `MapLibre`'s `speed`: `speed` × `curve` screens per
    second (default 1.2, about 1.7 screens per second)
duration: Milliseconds

### `fit_bounds(fit, padding=unset, pitch=unset, bearing=unset, max_zoom=unset, fly=unset, curve=unset, speed=unset, duration=unset)`

Moves the camera to frame a box: a ground box (`[west, south, east, north]`), or a box in space (a
building, a pipe underground: `{ bounds, bottom, top }`, altitudes in metres), all its corners within
the canvas less the padding, at the pitch and bearing given (default the current ones); an ease, a
flight with `fly`, a jump with `duration: 0`. Throws for a box that is not one (west past east, south
past north)

padding: Room left around the box, CSS pixels: one for all sides, or each (`top`, `right`, `bottom`, `left`,
    none on a side left out); default 40
pitch: The camera's pitch there, degrees (default the current one)
bearing: The camera's bearing there, degrees (default the current one)
max_zoom: The closest zoom, for a small box (default the map's)
fly: A flight zooming out on its way (`fly_to`, a far box), else an ease (`ease_to`); `duration=0` jumps
curve: How far the flight zooms out on its way, as `MapLibre`'s `curve` (default 1.42)
speed: Average speed when `duration` is not given, as `MapLibre`'s `speed`: `speed` × `curve` screens per
    second (default 1.2, about 1.7 screens per second)
duration: Milliseconds

### `get_bounds(then=None)`

Longitudes and latitudes the view covers on the ground: `[west, south, east, north]`. Across the
antimeridian they go past ±180° (`[170, -10, 190, 10]`), so that west stays less than east; every
longitude (-180 to 180) for a view of more than the world or with a pole in it: as a handle (`then=`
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
file). GRIB2 on a regular latitude/longitude grid, packed simply, in groups, in groups of spatial
differences (NOAA's GFS) or with CCSDS (Météo-France's AROME, ECMWF's open data); NetCDF-3 with the CF
conventions. `wind_fields` pairs a wind's components into the fields of `add_flow`; `options.signal`
aborts the reading: as a handle (`then=` gives it as plain data)

### `wind_fields(grids, which=None, then=None)`

The fields of a flow layer from grids: their east and north components (by their standard names
`eastward_wind`… or names `UGRD`, `u10`…; `which` names them) paired by time, level, ensemble member
and place, sorted by time. One component at one level, of one member and over one region: those of the
first found that `which` allows (a model's 10 m wind). Throws when an east component has several north
ones, none with its name: as a handle (`then=` gives it as plain data)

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

Height of the relief at a position as the map draws it, in metres (exaggeration included): from the copy of
its tiles the map keeps, as fine as the tiles loaded there; undefined without relief or where none is
loaded yet. Measured from the ellipsoid where the geoid raises the relief (the `geoid` option of
`TerrainOptions`, on by default for the IGN's model: some 44 m more than the altitude above the sea in
Paris), else from the zero of its source. For an altitude above the sea, as maps and signposts give
it: `altitude_above_sea`: as a handle (`then=` gives it as plain data)

### `altitude_above_sea(lon_lat, then=None)`

Altitude of the relief above the sea at a position, in metres (exaggeration included): `elevation_at` less
the geoid's height where the geoid raises the relief (NGF-IGN69 with the IGN's model in mainland
France), the same value elsewhere; undefined where `elevation_at` is: as a handle (`then=` gives it as
plain data)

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
    before); below 0 the time runs backwards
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
    before); below 0 the time runs backwards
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
without any of them (no `terrain`, no buildings) nothing hides anything: the whole range is seen. Off
the globe (a flat map, or from zoom 7 looking straight down, up to 10 tilted), neither the Earth's
curvature nor the air's refraction is counted: 10 km away the ground is taken 8 m too high, 50 km away
196 m. Several observers (16 at most): what any of them sees is seen, what is hidden from all those
that reach it is hidden, in the colors and opacity of the first. Undefined or none removes it; an
observer without a `position` as `[longitude, latitude]` or a color that is not a CSS color throws,
the viewshed left as it was

### `m.<any_method>(*args, then=None, **options)`

Any other method of isard's map (`GeoMap`), by its name in snake_case: `m.vector_tiles(style=...)`,
`m.add_control(...)`, `m.pick_feature(...)`. It answers the handle of what the method gives; `then=fn` gives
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
GeoDataFrame, a GeoSeries, a shapely geometry) taken through it, a frame with a CRS first brought to WGS 84. A
geometry alone is made a feature.

## Handles

An object of the page: what a call gave (a layer, a vector tile source, a marker), kept under its handle

### `get(name)`

A property of the object, as a handle: `model.get("storeys").at(0).load()`

### `set(name, value)`

Sets a property of the object: `m.js.set("hover_picking", {"layers": [layer]})`

### `value(then)`

The object as plain data (numbers, strings, lists and dicts, its functions left out), given to `then` once
the page has answered: `model.get("place").value(then=lambda place: print(place["elevation"]))`
