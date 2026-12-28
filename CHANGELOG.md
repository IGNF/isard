# Changelog

Every notable change of `isard`. The format follows [Keep a Changelog](https://keepachangelog.com), the
versions [Semantic Versioning](https://semver.org) (before 1.0.0, a minor version may change an API).

## [Unreleased]

### Added

- `VectorLayer.setOpacity(opacity)`, `getOpacity()` and the `opacity` option of `tiles.vectors()`: the layer's opacity
  as a whole, its fills and lines shown through as one image (what overlaps in it does not show through), as a raster
  layer's. It is the opacity of the ground's draw of the layer's pages, so changing it draws no page again; the
  layer's buildings and circles keep their own. `addPmtiles` and `addMbtiles` apply their `opacity` through it.

- Natively, tactical graphics are drawn as on the web: `isard-native --tactical JSON` takes `addTacticalGraphics`'
  options (`width`, `fillOpacity`, `textSize`) with the graphics the page gives `tacticalGraphic` (`sidc`, `points`,
  `options`), made by the same `defense::tactical` and drawn as the page's four layers (filled arrows, solid and dashed
  lines, labels) on wgpu and on Metal.

- `isard/react` exports a component for every declared feature layer: `<Extrusions>`, `<Symbols>` and `<Volumes>` join
  `<Circles>`, `<Fills>`, `<Lines>` (each `<Layer type="…">`); and `FirstPersonProps`, the props of `<FirstPerson>`.

- Natively, vector tiles of a source in another grid (an OGC API - Tiles tileset in Lambert-93, in a UTM zone…) are
  read as on the web: a layer whose tile URL is `isard_layers::vector_tiles::regrid::Regrid::template(tiles, &grid)`
  has each of its Web Mercator tiles made from the source's tiles by the tile's task (`task::download_and_run`).

- `ogcTiles` gives a vector tileset in another grid as Web Mercator tiles too (`regridded`: the `regrid:` URL
  template a style's source takes and the map zooms its matrices span; none where the grid's CRS is not built into
  isard). `ogcSource` reads it there.

- Natively, Cloud-Optimized GeoTIFFs (rasters and relief) and the tile tables of GeoPackages are read as on the web:
  `isard_engine::host::native::cog_grid` gives `add_raster` and `set_terrain` a COG's grid, read from the file with
  its first tile; `gpkg://<file>/<table>/{z}/{x}/{y}` tiles are read by `isard_layers::xyz::archive`.
- Python: `set_clip_volume`, made from the Rust declaration as `GeoMap.setClipVolume` is.
- Python: `add_raster`, `add_models`, `add_point_cloud`, `add_network`, `add_flow`, `add_street_wind`,
  `add_panoramas`, `add_projected_image`, `add_video` and `add_splats` are `Map`'s methods made from the Rust declarations, each
  option a typed keyword (its whole options still given by position: `m.add_raster(wmts)`); the same calls as the
  map's methods taken by name before, an options object's keys now in the declaration's order.

- `isard-layers::defense::tactical`: a military plan's tactical graphics computed in Rust (a symbol code read, its
  lines, arrows, areas and labels from its control points), for the native applications as for the page.
  `isard/military`'s `tacticalGraphic`, `tacticalKind` and `mergeTactical` are generated over it (a module of their
  own, `isard_defense_bg.wasm`, embedded in the package and compiled at the first graphic), in place of the SDK's
  hand-written TypeScript; the same graphics, checked against those recorded before (`tests/fixtures/tactical.json`).

- `Tiles3dLayer.coverage(area)`: where the layer's tiles stand inside a box, read from the tree the layer streams (down
  to its external tilesets' children: the cities of the IGN's Bâtiments 3D), its tilesets there read whether in view or
  not. The vector tiles' `buildings3d` takes it, in place of a second download of the `tileset.json` by the page
  (`city/tileset.ts` is gone). `isard-graphic-engine`'s streaming reads the tree where a caller looks besides the view
  (`Streaming::explore`, `region_ends`: several regions at once, a given number of tilesets deep). isard's generator
  sends a wait's parameters to the engine at each asking.

- `npx isard …` runs isard's command line (the Rust tool of `apps/tools`: `npx isard assets` for a closed network)
  from the npm package `isard`, without Rust, the way Biome ships its own: its binary for each platform in its own
  package (`isard-cli-darwin-arm64`, `isard-cli-darwin-x64`, `isard-cli-linux-x64`, `isard-cli-linux-arm64`,
  `isard-cli-win32-x64`), at isard's version, which `isard` lists as optional dependencies so that npm installs the
  machine's only; `bin/isard.js` runs it (`ISARD_BINARY` for another binary). The Release workflow builds the five
  binaries, publishes their packages before `isard` and attaches them to the GitHub release.

- `vectors({ extraLayers })`: style layers of the style's source drawn after the style's own, as `raster()` takes
  them (and `<Geometry extraLayers>` in React): a `fill-extrusion` layer raises the buildings a style draws flat (PLAN
  IGN's `bati_surf`). The `flood` and `globe-ign` examples raise theirs so.

- `addModels({ builtIn })`: a model isard makes in place of a file, the basemap's own: a broadleaved tree or a conifer
  (`'broadleaved'`, `'conifer'`, simplified for far away `'broadleaved-far'`, `'conifer-far'`), a street lamp, a bus
  shelter, a waste basket, a post box, a Wallace fountain, bicycle racks, a bench; a tree's `colors` (`trunk`,
  `crown`). Their meshes are made in Rust (`isard-graphic-engine::scene::solids`,
  `isard-layers::city::placed::models`) straight into the model layer, no glTF made by the page and read back.
  `VectorTiles.trees`, `lamps`, `furniture` and `addTrees` draw them.

- `Panoramas.setOpacity` / `getOpacity`: the panoramas' opacity changed after they are added.

- The native application shows images in the scene on both backends (wgpu and Metal), with the page's options as JSON:
  `--projected-image` (`map.addProjectedImage`'s, a photo thrown from its camera) and `--panoramas`
  (`map.addPanoramas`' 360° photos, the first shown). Their state and frame are shared by both renderers
  (`isard_engine::imagery`), and the frame's walk draws them: each projector's depth before the frame, the images over it.

- The native application shows the basemap's icons (road shields, points of interest) on wgpu and on Metal, as the
  page does. A style's sprites are now read by the engine on every host (`isard_layers::maplibre_style::sprites`): the host
  fetches a sprite's index and decodes its sheet (the page: `createImageBitmap`; natively: the `image` crate), the
  engine reads the index and cuts each image into the icon atlas the first time a label or a pattern shows it. The
  page's own cutting (`cartography/icons.ts`) is gone.

- The native application plays videos in the scene: `--video JSON` takes `map.addVideo`'s options (the video and its
  KLV metadata each a URL or a file's path, or a `camera` or `corners`), on wgpu and on Metal. Its frames come from a
  new port of `isard-system`, `VideoDecode` (a video's frame at a time), given by AVFoundation on Apple's systems;
  Linux and Windows answer "videos are not available on this OS yet". The map's clock drives the video, as Cesium's
  `VideoSynchronizer` does.

- The native app draws a raster of another grid, planned by the engine itself (`isard_engine::raster::Grid`: each
  Web Mercator tile planned from the grid, its source tiles fetched together, decoded at their own size and copied
  into the tile's mosaic by `Gpu::copy_image_at`, then drawn by the GPU): `--basemap plan-lambert93`, PLAN IGN served
  in Lambert-93, on wgpu and on Metal. The Metal app now draws its rasters' slot jobs (reprojected tiles, masks) as the
  wgpu backend does. The Géoplateforme's Lambert-93 levels are read in Rust
  (`isard_layers::xyz::geoplateforme::lambert93_grid`).

- The native applications draw the viewshed as the page does: its passes are the renderer's
  (`isard-graphic-engine`'s `renderer::viewshed`: each observer's cube of depths, its comparison, the tint and the
  coverage volume, as draw lists of the frame's walk), run by wgpu and by Metal alike; a picture of each proves it
  (`viewshed`). `isard-rhi` blends by maximum (`Blend::Max`). The shaders publish a first hook, `filter_color`
  (`shaders/shared/filter.wgsl`): a filter over the frame whose color a module fills, the viewshed's tint and volume
  the first two.
- Military symbols drawn in Rust, without milsymbol: `isard_layers::defense::symbols::image(sidc, size)` gives a
  symbol of MIL-STD-2525 or APP-6 as an image (RGBA and its anchor) from its code, natively and, through the new
  module `isard_military_symbols_bg.wasm` (`symbolImage`), in a browser. The frames, icons and modifiers are tables
  written from milsymbol (MIT) by `scripts/dev/military-symbols.ts`, the icons' letters Arimo's outlines, the
  rasterizer `tiny-skia`. First increment: MIL-STD-2525C's letter codes and MIL-STD-2525D and APP-6D's 20-digit
  codes of the units, equipment, installations, air, sea and subsurface symbols, their affiliations, the present and
  planned statuses, the echelons, headquarters, task force, feint and mobility; the text fields come later
  (`crates/domain/layers/README.md`). Checked against milsymbol's rendering of 487 codes. The SDK's
  `addMilitarySymbols` still asks milsymbol: the module is not connected yet.
- Python: `Map.set_orthographic`, `set_sky`, `set_atmosphere`, `set_loading`, `set_collisions`, `project`, `unproject`
  and `surface_at`, as the JavaScript map has them (declared in Rust once, `crates/domain/map/src/map/api.rs`,
  `navigation/api.rs`).
- Natively, military symbols are drawn as on the web: `isard-native --military JSON` takes `addMilitarySymbols`'
  options (`data`, `sidc` and the `symbol` fields as MapLibre expressions, `size`, `height`, `overlap`) and draws the
  points with isard's own symbols (`defense::symbols::DrawnSymbols`) through the page's `SymbolImages`, on wgpu and on
  Metal.
- Military symbols drawn in Rust, without milsymbol: `isard_layers::defense::symbols::image(sidc, size, fields)` gives a
  symbol of MIL-STD-2525 or APP-6 as an image (RGBA and its anchor) from its code, natively and, through the new
  module `isard_military_symbols_bg.wasm` (`symbolImage`), in a browser. The frames, icons and modifiers are tables
  written from milsymbol (MIT) by `scripts/dev/military-symbols.ts`, the icons' letters Arimo's outlines, the
  rasterizer `tiny-skia`. First increment: MIL-STD-2525C's letter codes and MIL-STD-2525D and APP-6D's 20-digit
  codes of the units, equipment, installations, air, sea and subsurface symbols, their affiliations, the present and
  planned statuses, the echelons, headquarters, task force, feint and mobility, and the text fields around the frame
  (designation, higher formation, date and time, quantity…: milsymbol's options, the image widened as milsymbol's).
  Checked against milsymbol's rendering of 503 codes, 16 of them with fields. The SDK's
  `addMilitarySymbols` still asks milsymbol: the module is not connected yet.
- `GroundLayer`, `ShaderLayer` and `Effect` are made from their Rust declarations, with the getters they lacked:
  `getBounds`, `getVisible`, `getTexture`, `getUniform` (ground), `getAnchor`, `getAltitude`, `getCounts`, `getIndices`,
  `getAttribute`, `getTexture`, `getUniform`, `getVisible` (shader), `Effect.values`; and the option `enabled` of
  `addEffect`. Python: `add_ground` and `add_shader_layer` are `Map`'s methods, each option a typed keyword.

- Natively on Metal, a map's frame runs the steps of the page's (`isard_layers::layered_map::view::MapView`, which
  both hosts hold), which closes these gaps: the layers bind the camera's depth (`FrameImages::scene_depth`, none
  before); the copies of the world are in the scene and in the pick; the pick draws over the map's
  whole relief (`Ground::relief_list`) within the map's clipping volume; a probe draws the layers' lists and the
  relief's, and for a floor only the layers carrying their ground; the sight lines count in the relief loaded off the
  view, with the viewshed's observers; a point cloud is prepared by the map's update, its nodes received and uploaded
  by the frame's steps; the raster layers' masks are prepared before the budgets are kept; a frame is asked while a
  probe is on its way back, and while labels fade.
- Natively, ground layers are drawn as on the web, on wgpu and on Metal: `isard_layers::relief::ground_layer::GroundLayer`
  runs an application's WGSL `ground(offset)` over the ground's tiles, drawn again by the common renderer (a custom
  material of the ground, `isard_graphic_engine::renderer::custom::GroundMaterial`) where the page's engine drew them
  with a pipeline of its own.

### Changed

- More of the public API is declared in Rust and generated: `lineOfSight`, `addLineOfSight`, `geoidHeight`, `stats`,
  `addPhoto`, `addTrees`, `addCrsGrid`, `addMgrsGrid`, `gridNorth` and `flowFieldsFromImage` of `GeoMap`, called as before,
  and the types they name, the report's, the picks', the masks' and `VectorTiles`' options'. A raster mask's three forms have
  their names (`PolygonsMask`, `VectorTilesMask`, `RasterTilesMask`) and so have a report's frames (`MapReportFrames`). An
  optional field of these types takes `undefined` as the other options do; with TypeScript's `exactOptionalPropertyTypes`,
  code passing one on (`MapReport.gpu`, `FeatureHit.node`) says `| undefined`.
- A network's arrays, a basemap's name and a COG's `ramp` are read in Rust only, with the same results and messages;
  `setBasemap('hillshade')`, which put the relief's shading in place of a basemap, throws as for any unknown one.
- `<isard-map>` tells every event of the map, the list made from their declarations: `isard-time` was missing.
- `map.report()` downloads its module with the first report (`isard_report_bg.wasm`): with your own copy of isard's
  files, copy this one too.
- What the TypeScript worked out a second time is read in Rust only, with the same results: the analysis of
  `map.report()` (`isard_map::report`), the clip volume's outline and handles (`isard_analysis::visibility::clip`, one
  call a frame instead of one a point), the metres a pixel covers, the bodies' and the atmosphere's sizes, colors and
  defaults (`isard_layers::backdrop::settings`). `body` or `atmosphere` given a value that is not one (another name, a
  body without its radius) throws, naming the option.
- What the engine refuses is thrown as an `Error` whose message begins with `isard:`, where some calls threw a text. A
  setting or a line of sight refused is not kept, one set while the GPU is lost is told in the console and left out of
  the map restored, a map refused at its creation leaves neither canvas nor engine in the page, and the map
  keeps its own copy of the `body` and the `atmosphere`: changing the object given changes nothing until it is set again.
- An MBTiles file whose metadata gives no `maxzoom` is read down to the deepest level of its tiles, on the web and
  natively: the web stopped at level 14, the native application asked for tiles down to 19 and left blanks.
- Vector tiles are styled and labelled faster: whether a style's expression reads the zoom or the feature is worked out
  once instead of for every feature (styling a tile of Paris under Liberty takes 45 % less time), and the roof under a
  label is searched ring by ring rather than building by building (the labels of that tile take a third less).

- The page's engine is a binding: the crate `isard-wgpu` of `legacy/crates/renderers/wgpu` is `isard-bindings-engine` in
  `bindings/engine`, its exports to JavaScript each in the module of its trade (`cartography`, `data`, `relief`,
  `geodesy`, `city`, `lidar`, `imagery`, `weather`, `networks`, `analysis`, their names checked by
  `scripts/lint/trades.ts`; `camera`, `settings`, `custom`, `xr` and `engine` beside them). The module `isard_webgpu`
  and every export are unchanged: `tests/fixtures/engine-exports.txt` lists its types, functions, methods and fields.
  `legacy/` is deleted; the lint now keeps the crates of `crates/` from depending on `bindings/` and `apps/`, and the
  other bindings from the page's engine. The software bill of materials lists the seven modules embedded in the
  package's JavaScript too.
- A map's view holds what every host gave the same way: the callback asking for a frame (`MapView::redraw`) and the
  pixel ratio (`MapView::pixel_ratio`); a host asks for a later frame through one method (`ViewHost::wake_at`) and keeps
  the earliest only. On the page, the frame that copies the depth of the view the camera stopped on shares that one
  timer instead of a timer of its own; natively on Metal, it no longer postpones an earlier one already asked. So every
  frame of a move asks for it until it is due, and a street wind square that failed for its retry: a frame asked for
  sooner by something else no longer makes them lost.
- One frame for both hosts: `isard_layers::layered_map::frame::ViewFrame` is the only implementation of the renderer's
  `FrameSource`; the page's engine and the native application each implement the port `ViewHost` (where the frame goes,
  the clock and the wake-ups, their own layers, effects and images in the scene) and no longer write the frame's steps.
  `MapView` gains the steps that were each host's: `prepare_targets`, `upload_ground`, `relief_arrived`,
  `prepare_viewshed`, `prepare_sights`. Natively this follows the page: the camera's depth is drawn for its readers only
  (always while the sun casts shadows, as the application's does), the relief's ground alone is drawn for the layers
  reading it, a frame is asked when relief arrives during a frame, when a viewshed's observer waits for the relief under
  it, and with lines of sight when the probe's answer changed or is on its way back, what the raster layers draw into
  their pages goes with the frame's commands, and the ground's draws are uploaded only when there are some. The images
  in the scene are prepared by one function (`isard_layers::imagery::layer::prepare_images`): the projectors' shared
  depth is made when an image is thrown in the frame, and a depth the GPU does not make is an error on every host.
- One view of a map for both hosts: `isard_layers::layered_map::view::MapView<B, H>` holds the map, the renderer, the
  backdrop, the frame graph's targets, the depth copy, the labels' placement, the probes, the sun's shadows and the
  swipe, and runs the frame's steps the page's engine and the native application each wrote (`take_results`,
  `upload_next`, `show_labels`, `prepare_depth_copy`, `observed_relief`, `update`, `prepare_shadows`, `scene`,
  `draw_pick`, `run_probe`, `frame_drawn`). A host drawing layers outside the draw lists prepares them through the
  port `OwnLayers` (the page's own WebGPU layers; `()` natively). The page's `layer::Frame` keeps what these layers
  read.
- On the page, a 3D Tiles layer and a point cloud are told the memory budget the map unloads their tiles by
  (`Map::tiles_budget`: the map's budget less the pools of its raster layers and of its relief), as natively. They
  were told the budget less the relief's pool alone, so on a map with raster layers they asked for tiles up to a size
  the map did not keep.
- A layer writes its lists into the frame's scene itself: `Layer::lists(scene, layering)` (`isard_map::map::layer`)
  replaces `list` and `stages`, so no list of lists is made for each layer at each frame. The scene's lists are
  assembled once for the page's engine and the native application (`isard_layers::layered_map::frame_scene`).
  `Layer::scene` and `scene_mut` are `as_any` and `as_any_mut`; `Layers::scene_layer` is `layer_of`.
- Natively on Metal, vector tiles' labels that cannot be shown are warned of and the frame is drawn, as on wgpu (the
  frame stopped with the error); the frame, the gestures and the tiles' retries read one clock.

- The page's engine draws its frame through the renderer every backend shares (`Renderer<Wgpu>::draw`, as the native
  Metal application): same pictures, same passes. What changes on the page: `gpuTimings()` counts the compute of a 3D
  Tiles layer's splats and, with a custom WebGPU layer on the map, the passes before the page draws, to no part.

- `legacy/crates/engine` (`isard-engine`) is deleted, nothing changed in what is drawn or loaded. What an engine holds
  is `isard_layers::layered_map::LayeredMap`: the map of `isard-map` and, beside it, what its layers share (the sprites,
  the fonts, the vector tiles' loading, the placed things, the task hosts, the clipping volume, the sight lines, the
  viewshed). A vector tile layer that cuts a raster layer is drawn by the map's own loop
  (`isard_map::map::masks::draw_polygon_masks`), asked through two methods of `Layer` (`cuts_with_polygons`,
  `polygons_to_come`). The layers' host is `isard_layers::layered_map::host::LayersHost`, on the clock, the console
  and the tasks of the raster host (`RasterHost::error` added). `RasterLayer` has one type parameter, its host: its
  polar caps are `Caps<H>`.

- Natively, a camera flight's destination is loaded in advance as on the web: the raster layers and the relief keep
  its tiles, the 3D Tiles layers load its tiles while the camera flies there. The native app gave its layers no
  destination before.

- The rasters are `isard-layers`' and the ground's tiles the map's, nothing changed in what is drawn or loaded: the
  altitudes kept on the CPU, the tiles' pyramid and the ground's own tiles under the map (`isard_map::ground::{kept,
  pyramid, tiles}`), `type Altitudes` gone from `Layer`; a raster's polygon mask in `isard_layers::xyz::mask`, its jobs
  in the pool's slots in `isard_graphic_engine::renderer::pages::slots`; its tiles, its host (`RasterHost`), one
  attempt at a tile, the blank tiles and the grids in `isard_layers::xyz::{tiles, host, native, attempt, blank, grid,
  file_grid, source_images}`; the raster layer itself `isard_layers::xyz::layer::RasterLayer` (formerly
  `isard_engine::raster::RasterSource`), the relief made from `setTerrain`'s options in `isard_layers::relief::layer`.
  The page's raster types are the wgpu engine's (`render/layers/raster/page.rs`), the platform's clock, tasks and
  console `isard_system::platform`. `legacy/crates/core`, `isard_engine::{host, raster}` and `isard_scene::raster`
  are deleted.

- The Rust 3D Tiles layer is `isard-layers`': `isard_engine::tiles3d` is `isard_layers::city::tiles3d::layer`, one
  `Tiles3dLayer` for every renderer (no `TileBackend` any more), made with where its tasks run, how its images are
  decoded and what it asks of its application (`Tiles3dHost`). What a layer asks of its application is
  `isard_map::map::host::LayerHost` (`isard_layers::lidar::layer::Host` before). In a browser, a texture of a 3D tile
  or of a model the GPU cannot make is said in the console, as natively.
- Natively, a raster layer is draped on a 3D Tiles layer and on a model layer as in the page: `Engine::set_drape`
  hands the drape to the layer itself (`Layer::set_drape`, said by the four layers a raster drapes on: 3D Tiles,
  extrusions, a vector tiles layer's buildings, models), where it named each layer type, two of them in the page's
  build only. Pictures of a raster draped on extrusions and on a 3D Tiles mesh compare wgpu and Metal.
- `Drape` (what `setDrape` and the `drape` option take) is declared in Rust and generated with the other types: its
  `faces` and `opacity` may be given `undefined`, and Python's `drape` keyword of `add_tiles3d` and `add_models` is
  typed as the dictionary it takes.
- A pick at a point (`pickFeature`, `pick`, `'hoverfeature'`) answers what is drawn there: lines, circles and a
  network's edges are no longer drawn 8 pixels wider in the picking pass, so a point 4 pixels beside a thin line no
  longer picks it (MapLibre's `queryRenderedFeatures` tests a point against the drawn width). A tolerance is the pick's
  `radius` (`GeoMap.hoverPicking.radius` for the hover).

- A vector style's fills and lines are drawn into the ground's composed pages, on flat ground as over the relief
  (`isard_graphic_engine::renderer::draping`: a page of 512 texels a ground tile, the raster layers under them
  composed first, the style drawn over them from the page's own view), in place of a draw a sublayer and a tile in
  each frame and, over the relief, of prisms marked in the stencil, pixels colored off the frame from the ground under
  them and line pieces sorted by their parts. The ground then reads one page a tile and the style costs nothing in a
  frame where nothing changed; a page is drawn again when a vector tile over it arrives or changes and when the style
  changes. Each page is drawn at the zoom of its own ground tile (the level before the tile's: `draping::tile_zoom`),
  as MapLibre's terrain and Cesium's imagery choose a draped tile's level from its size on the screen: a zoom draws no
  page again, the ground's tiles change level (held near the threshold by their hysteresis) and bring their pages, a
  line's width within 41 % of the style's, as a raster tile of it; in a tilted view the ground near the eye has finer
  tiles, its lines as wide and as sharp as the style says there (a fill layer's and a line layer's pages over the
  relief are drawn at the camera's zoom, four times a level, within 9 %). A vector tile is styled at whole zooms, from
  the level before its own to two past it (six for the source's deepest), its two colors at its level and the next,
  so that a page reads the style's own stops. A dash of a vector style's line covers the share of a pixel it lies on
  and carries its line's caps, as a canvas and MapLibre draw it (a thin dotted path had lost a third of its ink). A
  vector style's circles still face the screen (`circle-pitch-alignment: viewport`, MapLibre's default; the former
  drawn images laid them on the ground) and are now smaller further away in a tilted view, as MapLibre's
  `circle-pitch-scale: map`, at the camera's zoom. On wgpu and on
  Metal alike (an off-frame list may be drawn from a view of its own: `Resources::offscreen_view`). A fill's edge is
  as sharp as a page's texel on the ground, no more exact to the screen's pixel, and a line is as wide on the ground
  as its page's level says (narrower far away in a tilted view). A vector style's lines are still picked in the frame; its fills are
  no longer in the features' ids the effects read. Drawn by the GPU where the workers' canvas drew the images, a
  vector style over the relief takes a few more draws a frame while pages are drawn (a draw a tile for its sublayers
  of lines, one for a page's consecutive fill sublayers of the same slots, and its upright circles in the frame):
  some 12 more in Bâtiments 3D, some 28 in the flood example (52 before), for no more time measured.

- The map's vector basemaps (`basemap: 'ign-plan-grey-vector'`…), the vector archives (`addPmtiles`, `addMbtiles` of vector
  tiles) and the viewer's style are a `VectorLayer` (`tiles.vectors()`), no longer a `RasterLayer` of images the
  workers drew: `map.getLayers()` and `addPmtiles`'s `VectorTiles` hold a vector layer, which has no `setSaturation`,
  no mask and cannot be the raster of a `Drape` or of a `RasterMask`; nothing else draws a vector style into images
  to drape or to mask with. What they kept of the images: they are a backdrop the picking does not answer
  (`pickFeature`, `pick`, `'hoverfeature'`), an archive's `opacity` applies to the whole layer, the basemap's
  buildings are flat in their color and its streets do not glow at night. What changes: a vector archive's
  `fill-extrusion` layers are raised (buildings in relief, as any `tiles.vectors()`; leave them out with
  `map.vectorTiles({ style }).vectors({ layers })`), and its `vectors()` layer is credited with the archive's
  `attribution` like its labels.

- A style's `raster` layers (a hillshade or an ortho mixed with its vectors: OpenFreeMap Liberty's shaded relief up to
  zoom 7) are raster layers of the map placed under the style's vector layer by `tiles.vectors()` and by the vector
  basemap, at their `raster-opacity` at the camera's zoom, moved and removed with it; the backgrounds before them in
  the style are drawn under them. A fill or a line before a raster layer in a style stays over it.

- Fills and lines drawn into the ground's pages over a raster layer whose source stops short of the view's level (an
  ortho or a shaded relief of few levels under a vector style) are as sharp as over the others: the pages are then the
  ground's own tiles', not the raster's enlarged ones.

- A layer drawn into the ground's pages keeps its place in the stack: after a layer drawn into the frame (circles,
  buildings, models between a raster layer and a vector layer), on another side of a swipe than the raster layers
  under it (`setSwipe({ layers: [vectorLayer] })`), or at an opacity of its own, it has pages of its own, drawn by a
  draw of the ground at its place. The labels end no run of pages: they stay over them.

- A fill or a line of a vector style moved by pixels of the screen (`fill-translate-anchor: viewport`) is drawn again
  into its pages as the camera turns, a degree at a time.

- A vector style's `line-dasharray` is read up to four lengths (dash, gap, dash, gap); the images drew any number.

- A vector tile's features are styled over a level either side of the tile's own (half a level before; from a level
  under it for a tile of the deepest level, then at its own, two and six past it): a page of the ground or a frame a
  level off the tile's, while either changes level first, draws its lines as wide as the style says there (a road was 8
  to 9 pixels wide for 5 to 6.5 while zooming out past a level).

- A dash of a vector style's line has its line's caps (`line-cap` round or square: half a width past each end, as a
  canvas and MapLibre draw it), and a dashed line with a dash of no length and butt caps draws nothing. The dashes of
  every line (a vector style's, a line layer's) cover the share of each pixel they lie over, where a smooth step two
  pixels wide left a thin path's short dashes a third lighter.

- A fill layer's fills over the relief are no longer in the features' ids the effects read (`ids: true`,
  `feature_at`), as a vector layer's fills: on flat ground they still are.

- A 3D Tiles content's task and a model layer's glTF binary run in one call of the 3D Tiles module in the decoding
  workers (slice 27.2c): `runTiles3dTask` downloads the content through the `Fetch` port, and both decode the file and
  prepare its images for the GPU in Rust (`createImageBitmap` through `isard_system::web::images`, straight alpha and
  no color space conversion as for raster tiles; an opaque image compressed in BC1 or ETC1; KTX2 transcoded). A model's
  glTF binary is still downloaded by the worker while the module loads (a map's first model is the module's first
  task). `isard_ktx2_bg.wasm` is now the 3D Tiles module built with basisu, loaded only when the 3D Tiles module hands
  a file over to it (`TaskHandOver`), which then runs the same task on the same bytes; a file with KTX2 images is
  recognized by the name `KHR_texture_basisu` in its bytes. `isard_draco_bg.wasm` stays the decoder alone: a file
  with Draco geometry comes back with its Draco requests, decoded by it, and the same module runs the task again
  with their geometry (a Draco build of the 3D Tiles module carried that module twice: the Draco example's first
  image was 0.26 s later on Fast 4G). The worker's TypeScript image preparation, Draco orchestration and BC1/ETC1
  canvas read are gone; the module exports `downloadTiles3dContent`, `dracoRequests`, `isSogFile`, `decodeModel`,
  `compressImage` and `transcodeKtx2` are removed (internal, not in the package's entries).

- Python: `Map`'s constructor is made from the Rust declaration of `GeoMapOptions`: every option of `GeoMap.create`
  a typed keyword (the camera's, the settings', `terrain`, `time`, `sun`, then `body`, `projection`, `basemap`,
  `quality`, `preset`…), then the widget's `height`; its keywords are keyword-only (`center` no longer by position,
  which no example nor page of the docs did), `basemap`'s hint the names of `BasemapName`. The widget's start view
  (all of France: `center=(2.35, 46.6)`, `zoom=5`) is declared in Rust (`py_default` on the camera's fields); the
  same options sent to the page.

- Python: `Map.add_tiles3d` is made from the 3D Tiles layer's declaration: every option of `Tiles3dOptions` a typed
  keyword (`max_screen_space_error`, `opacity`, `point_size`, `color`, `feature_color`, `time`, `geoid`, `facades`,
  `compress_textures`, `drape`); the same layer added.

- React components and `<isard-map>`'s attributes generated from the Rust declarations: `<StreetWind>`
  (`component` on its map layer), `<ClipVolume>` and `<FirstPerson>` (`component` on `setClipVolume`, `setFirstPerson`),
  `LayerHandles`, `isard/react`'s entry, and the 15 attributes (`attribute` on the camera's fields, the map options'
  and `setTerrain`'s value). `<FirstPerson>` with new props now sets the new view at once, no longer the camera
  turning around a point in between (as `<ClipVolume>` did already). `FirstPerson`'s signature reads
  `(view: FirstPersonProps)`.

- What a map's description gives by layer type is generated from the Rust declarations (`description = "<type>"` on a
  map layer): `LayerSpec`, `map.add`'s dispatch, and the keys the bindings and `map.setSpec` compare (those `setStyle`
  takes, those set at creation only, those a setter of the layer's own takes, with the value given for undefined), in
  `map/layer-descriptions.api.ts`; the ground, shader and trees layers, whose classes are still hand-written, in
  `map/layer-descriptions.hand-written.ts`. Characterized first (`tests/fixtures/layer-changes.json`: every key of
  every type, and `setSpec`'s engine calls), identical but for what the declarations say better: a flow layer's
  `clock` and a model layer's `storeys`, `glow` and `highlight` are set by their setters instead of the layer made
  anew; a flow layer's `field` and a model layer's `altitudeReference`, which no setter takes and whose change was
  dropped, now make the layer anew. The diff itself stays in TypeScript, an exception written in
  `docs/contribute/target.md` (a JSON crossing writes out the data the page compares by identity: 31–37 ms for 5,000
  polygons against 0.02 ms). Public surface: `LayerSpec` lists its types in the declarations' order and
  names `HandWrittenLayerSpec` (now exported: the ground, shader and trees layers' descriptions, not declared in Rust yet), `FeatureType` is `FeatureLayerType` (the same six types), `<Layer>`'s default type
  parameter follows.

- The engine's tasks on the web go through one host, one protocol and one worker script (slice 27.2a, MapLibre's
  form). `isard_system::web::tasks::WebTasks` is the web `Tasks` host for the tasks of every kind, built with its
  task's name; the engine takes the page's side once (`Engine.setTasks(host: TaskHost)`) and gets every result by
  `taskArrived(task, id, words, attached, last)` or `taskFailed(task, id, error)`. The page's pool is
  `decoding/task-pool.ts` (`TaskPool`: the least busy worker, the worker of an affinity key, cancellation, the page
  itself without workers), its protocol `decoding/tasks.ts` (`start`, `cancel`, `forget`, `broadcast`, a result in
  8-byte words), each task's function in its trade's `worker/` folder. Removed from the engine's module:
  `setModelTasks`, `setTiles3dTasks`, `setPointCloudTasks`, `setGridTasks`, `setStreetWindTasks`, `modelArrived`,
  `ifcStoreyArrived`, `modelFailed`, `tiles3dArrived`, `tiles3dFailed`, `pointCloudArrived`, `pointCloudFailed`,
  `gridsArrived`, `gridsFailed`, `streetWindArrived`, `streetWindFailed` and the interfaces `ModelTaskHost`,
  `Tiles3dTaskHost`, `PointCloudTaskHost`, `FieldTaskHost` (none was in the package's public entries). The built files
  keep their names (`decoder.worker.js`, `decoder.page.js`) and the options theirs (`workers`, `workerUrl`). What
  changes for a page: a wasm module that failed to load in a worker (the 3D Tiles, Draco, KTX2, COLLADA, IFC or SOG
  module) is loaded again by the next task that needs it, as the point cloud and grid modules already were, instead of
  failing every later task; a task's input is transferred to its worker, no longer copied a second time; a file of
  grids, a street wind square, an IFC model and its elements' properties count in a worker's load like the others.
  Each worker gets one `broadcast` message per kind of task when it starts (an empty state, which no task reads yet).
  A model task whose input cannot be read now fails in its worker and comes back through `taskFailed`, instead of
  failing on the page before the task is sent.
- The clock, the tasks of the frame's thread and the console are `isard-system`'s, no longer the legacy engine's host
  (`isard_engine::host`): the `Clock` port reads the time too (`now`, milliseconds on a monotonic clock), natively
  `isard_system::native::local` holds what a thread that never waits asks (`spawn`, `run_tasks`, `Local`, `Abort`,
  `LocalNetwork`, formerly `host::native::Network`, and `LocalFetch`) and `native::console` the standard error, in a
  browser `web::console`. A native application imports `run_tasks`, `Abort`, `LocalFuture` and `LocalNetwork` from
  there. The host's own `block_on` is gone (`isard_system::native::block_on`).

- `addMilitarySymbols` takes its symbols' images through a contract, `provider` (`MilitarySymbolProvider`: a symbol
  code, a size and the symbol's fields in; an RGBA image and its anchor out), asked once per symbol as MapLibre asks
  for a style's missing image, in place of `milsymbol`. milsymbol is its web implementation:
  `addMilitarySymbols(map, { provider: milsymbolProvider(ms), … })` (Python: `ref("milsymbol:provider")`). A code the
  provider does not draw is absent. A symbol's `size` is the layer's only (no longer overridden by `symbol`'s
  fields). Natively the same contract is the trait `isard_layers::defense::symbol_images::SymbolImageProvider`,
  which isard's own symbols fulfil (`defense::symbols::DrawnSymbols`, feature `military-symbols`); without a
  provider the symbols are absent. What the layer chooses (the image's name, the size asked, the icon's offset) is
  Rust's (`isard-layers::defense::symbol_images`), `addMilitarySymbols` and `addTacticalGraphics` are declared in Rust and
  generated (wasm-facade's new pattern `layer_group`: feature layers added together with ready-made options). The
  types `MilitaryHost`, `TacticalHost` and `MilsymbolOptions` are gone (the functions take what they use of the map,
  `Pick<GeoMap, …>`); `MilitarySymbolImage` and `MilitarySymbolProvider` are new.

- Vector tiles of a source in another grid (`ogcSource(url, { tileMatrixSet })`) are recomposed into Web Mercator
  tiles in Rust (`isard_layers::vector_tiles::regrid`, the tile written by `vector_tiles::mvt_writer`), by a module of
  their own in the map's workers (`isard_regrid_bg.wasm`, loaded with the first such tile, given the source tiles'
  bytes as downloaded), in place of the SDK's TypeScript (`cartography/regrid.ts`, `clip.ts`, `data/mvt-writer.ts`,
  gone): the same source tiles asked and the same features made as the former code, recorded for Lambert-93, a polar
  grid, WorldCRS84Quad and `AdV_25832` (`tests/fixtures/regrid.json`, `crates/domain/layers/tests/regrid.rs`). The
  features keep their ids. The source's URL and its zooms are `ogcTiles`' (`regridded`); the reprojection module
  (`isard_reprojection_bg.wasm`, `bindings/reprojection`, `cartography/grid.ts`), which had no other caller, is gone.

- Cloud-Optimized GeoTIFFs and GeoPackage tile tables are read in Rust: the TIFF structure and its tiles by
  `isard-graphic-engine` (`formats::tiff`, checked against the `tiff` crate), a COG's grid, colors and values by
  `isard-layers` (`xyz::cog`), a GeoPackage's tile tables by `xyz::archive::geopackage`. The engine plans a COG's
  tiles and the GPU reprojects them, as any other grid; its tiles are still decoded in the map's workers. A COG's
  relief is resampled by the engine from the file's values. `map.addGeoPackage` and `GeoPackageOptions` are generated
  from their Rust declaration. A COG, as the other grids, can no longer be masked by data nor mask another raster
  (a mask of polygons cuts it).
- `openGeoPackage(url)` no longer gives `grid(table)` and `tile(table, z, x, y)`: `map.addGeoPackage` reads the tile
  tables.
- Nothing plans a raster's tiles in the page any more: `cartography/resample.ts` (the mosaics drawn in the workers),
  the workers' `reproject` work, `grid.ts`'s planning and the reprojection module's `planTile` are gone with their
  last users (COG, NITF); the module keeps the zooms of a vector tileset in another tile matrix set (`ogcSource`). A
  raster's `loader` gives the engine images only.
- NITF files are read in Rust (slice 13.6): `isard-graphic-engine`'s `formats::nitf` reads a file's images (header,
  subheaders, blocks uncompressed, JPEG or of CADRG's and CIB's vector quantization, corners) and `isard-layers`'
  `xyz::nitf` makes each image a grid of its own placed by its corners, its tiles of 256 pixels made from its blocks
  (`nitf://<file>/<image>/{z}/{x}/{y}`). `map.addNitf` is declared in Rust and generated; the engine plans its tiles
  as any raster's of another grid (`addRaster`'s new `corners`: a grid known by its four corners alone, their longitudes and
  latitudes top left, top right, bottom right, bottom left, as the `coordinates` of MapLibre's image source), the
  map's workers make them through a module of its own (`isard_nitf_bg.wasm`, loaded with the first NITF file: a
  PMTiles or MBTiles file never loads its JPEG decoder), and the native applications read the same files (`isard-native
  --nitf`). Checked against what GDAL reads in `tests/fixtures/nitf/` (`scripts/test/nitf-fixture.py`). `IGEOLO`
  corners are now the centers of the corner pixels, as the standard and GDAL have them (an image moves by half a
  pixel); blocks laid band after band (`IMODE` `S`) are read; pixels past an image's columns and rows (its last
  blocks' padding) are no longer drawn. `parseNitf`, `blockPixels`, `jpegBlock`, `nitfGrid` and their types
  (`NitfFile`, `NitfImage`, `NitfCorner`, `RpfFrame`) are no longer exported: the SDK's TypeScript reader is gone
  (`cartography/nitf.ts`, `nitf-tiles.ts`, `nitflayer.ts`).

- The lines of sight are read, placed and drawn in Rust. `isard-analysis` (`visibility::sight`) reads the page's objects
  (`LineOfSightEnds`, `LineOfSightOptions`: its TypeScript types are generated from them, with `LineOfSightResult`,
  `SightProfilePoint` and the new `SightObstacle`) and builds a line's result, the first surface in the way and the
  relief's profile under it; the engine gives it the relief's altitude, the crate not knowing the layers. The lines
  are drawn by `isard-graphic-engine` as a list of the frame (`renderer::outlines`, the material `Outline`), on wgpu
  and on Metal alike: the native application draws the lines given to `Map::set_sight_lines`. The solid scene's depth
  from a viewshed's observers is drawn by the frame's walk as a projector's is (`SceneAnalyses::observer_depths`, a
  face of the cube a node), in place of the wgpu engine's own passes. `map.lineOfSight` and `addLineOfSight` are
  unchanged for the page, but: a line's color that is not a CSS color throws (it was drawn black), and so does a point
  without a longitude and a latitude; a profile's `ground` and an obstacle's `height` are left out where no relief is
  loaded (they were `undefined`). The engine's `lineOfSight` takes the ends and returns the result, `setSightLines`
  takes the lines' options.

- The clipping volume is read in Rust, and its API is generated. `map.setClipVolume` and `getClipVolume` are declared in
  `isard-analysis` (`visibility/api.rs`) with the volume's types (`ClipVolume`, `ClipBox`, `ClipCylinder`,
  `ClipPolygon`), and the engine reads the page's object itself (`visibility::clip`: its foot's center, a polygon's
  vertices in metres, its section's color) instead of ten numbers prepared by the page. The engine's map keeps the
  placed volume for wgpu and Metal alike, so the native application's frame is cut as the page's is. An object that
  is not a volume (no `shape`, a size missing) now throws instead of being ignored. The visibility computations
  (clipping volume, lines of sight, viewshed's observers) moved from the legacy core to `isard-analysis`.

- The network layer is declared in Rust (`isard_layers::networks`, out of the old core and scene): its class
  (`networks/network.api.ts`), its options and `NetworkStyle` are generated, the engine reads the style from the
  page's object (its ramp with it: `setNetworkRamp` is gone, and the 25 numbers of `setNetworkStyle`), and takes the
  nodes as 32-bit Mercator offsets from the first one, at the first creation as after a lost GPU (exact to the
  centimetre across a region). `NetworkLayer` gains `getValues`, `getCosts`, `getEdgeWidths` and `getStyle`;
  `setValues(undefined)` draws every node unreached.

- A GeoJSON symbol layer's labels (`map.addSymbols`) are shaped by the engine, as a vector tile's are: the page
  evaluates the layer's style for each feature and gives it to `labelFeatures` (`isard-layers::labels::features`), which
  shapes the texts and lays out the icons with the vector tiles' code and packs their glyphs; the engine reads the glyph
  ranges it asks the page to fetch (`addGlyphRange`). The page's shaping (`glyphs.ts` `shape`), icon layout (`icons.ts`
  `layoutIcon`) and glyph reader (`glyph-ranges.ts`) are gone. `TextPart` is declared in Rust. A GeoJSON layer is
  labelled once as a whole, not cut into tiles. A text's number (which tells labels apart from one set to the next) is
  now a hash of the text, as a tile's; a line in a geometry collection is labelled along it as a line feature is.

- A vector basemap's labels (`VectorTiles.labels`) follow the tiles of the style's vector source the engine streams
  (as MapLibre's symbol layers follow their source's pyramid), never deeper than the map's zoom (floored, as MapLibre's
  `coveringTiles`): a tile drawn deeper near the camera gives way to its tile at that level, whose labels come from a
  task of labels alone when it is not drawn (`TiledLabels::label_tiles`); the tiles cut from one source tile all at one
  level, its deepest there, so that its labels are numbered alike and placed in its order, the source tiles in MapLibre's
  order (level, then column and row); each tile's labels kept and joined by the engine
  (`isard_layers::labels::layer::TiledLabels`) in MapLibre's placement order (the deepest tiles first, then by column
  and row) and moved with the atlases after a GPU loss; a style layer's labels show while the map's zoom is in its
  `minzoom`..`maxzoom`, whatever the zoom of the tile they were cut at (as MapLibre hides a layer by the map's zoom); the
  `maxTiles` option is gone. The native application labels through the same layer (all the style's symbol layers; no icons natively yet).
- The photos and videos in the scene declared in Rust (slice 24, `isard-layers::imagery::api`) and generated by
  wasm-facade (`imagery/projected-image.api.ts`, `imagery/video.api.ts`) over their page side
  (`imagery/scene-images.ts`: the photo read, the `<video>` element and its frames): each is one layer of the engine
  (`addSceneImage`, `setSceneImagePlace`, `setSceneImageOpacity`, `setSceneImageKlv`, `setSceneImageTime`,
  `setSceneImageFrame`; removed by `removeLayer`, made again in a new engine as every layer is), in place of
  `addProjector`, `setProjector`, `removeProjector`, `setProjectorImage`, `setProjectorKlv`, `setProjectorTime`,
  `addQuad`, `setQuad`, `removeQuad`, `setQuadImage`; a video moved from a camera to a quad stays the same layer. API:
  `addProjectedImage` returns the layer at once (shown once its photo is read, no longer a `Promise`); `Video.klv` is
  `getPackets()` (`setPackets` gives packets read elsewhere), and `getCamera`, `getCorners`, `getOpacity` are new;
  `VideoOptions` is one interface (`camera`, `corners`, `klv` each optional; `VideoPlace` is gone); both take
  `before`. `map/in-scene.ts` keeps only what the effects and the followed WFS share.

- A drone video's KLV metadata read by isard's Rust (slice 24.3): `parseKlv`, `klvCamera` and `klvCameraAt` are
  generated from `isard-layers::imagery::klv` into a module of their own, compiled at their first call
  (`bindings/imagery`, `imagery/module.api.ts`, the packets and cameras crossing as JSON: the map module compiled with
  the first map stays as it was; `imagery/klv.ts` is gone), with `KlvFrame` and its `KlvPlatform`, `KlvSensor`, `KlvFrameCenter`, and
  `ProjectorCamera` declared once in Rust. `klvCameraAt`'s second parameter is named `seconds`. A video given its
  metadata hands its packets to the engine once (`setProjectorKlv`), which takes each frame's camera from them at the
  video's time (`setProjectorTime`), aimed at the relief it has loaded: the page no longer computes a camera per frame.
  The engine takes a projector's camera and a quad's corners as JSON (`addProjector`, `setProjector`, `addQuad`,
  `setQuad`), its angle of view up made from the image copied; the ten numbers of a camera (`cameraNumbers`) are gone.
  The generator: an embedded module's function, parameter or record marked `json` crosses as JSON.
- A calibrated panorama set's files read by isard's Rust (slice 24.3): the orientations (each attitude turned to true
  north by `isard-geodesy`'s `Attitude`) and the cameras' calibration in `isard-layers::imagery::read`, called through
  the imagery module. The positions are converted, and the grid's north taken, through the geodesy module (`getCrs`'s
  CRSs: built in, registered by a proj4 definition, or an application's object, which now works for panoramas too),
  the imagery module carrying no projection of its own. The engine's `setPanorama` takes
  the cameras as JSON, as their calibration file gives them, in place of 25 numbers each; a 360° photo's camera is a
  calibration too. A panorama's `heading` is its attitude's once turned to true north (pitch and roll counted: within
  0.1° of the file's heading plus grid north).
- A photo standing where it was taken made by isard's Rust (slice 24.3): its surface (a flat frame, a 360° band), its
  image's size and its glTF binary in `isard-layers::imagery::photo`, the binary written by
  `isard-graphic-engine::formats::gltf::write_glb`. `photoModel(image, shape)` is generated into the imagery module, its
  second parameter (`PhotoShape`: `projection`, `fov`, `span`, `height`, `distance`) now required (`{}` for the
  defaults); `PhotoOptions` comes from `types.ts`. `imagery/photos.ts` (`photoMesh`, `imageSize`) is gone.
- The images projected onto the scene drawn by `isard-graphic-engine::renderer::projections` (slice 24.2): a panorama's
  images, a projector's, an image on four corners, each a list of one draw (`Material::Panorama`, `Projector`, `Quad`)
  encoded by the backend like any other, its images copied through the GPU's memory (`Gpu::picture`, `copy_image`
  taking a video's frame or a canvas). `legacy/crates/renderers/wgpu/src/engine/media` is gone. The web API is
  unchanged.
- The imagery's computations in `isard-layers::imagery` (slice 24.1): a video's KLV metadata (MISB ST 0601) read in
  Rust (`klv`: checked against MISB ST 0601.8's example Local Set and the SDK's reading, `tests/fixtures/klv.json`),
  a panorama's cameras (`panorama`) and a projector (`projector`); where a projector or a viewshed looks from in
  `isard-map::camera::observer`; a quad's projective texture coordinates in `isard-graphic-engine::renderer::projections`.
  `legacy/crates/core/src/imagery` is gone. The web API is unchanged.
- The point cloud layer is in `isard-layers::lidar::layer` (slice 21.5), drawn the same way by wgpu and Metal: its files
  streamed, its tasks, its nodes on the GPU, its draws and counters; a point picked placed by `lidar::pick`.
  `legacy/crates/lidar` is gone. The native application shows a point cloud (`isard-native --pointcloud <url>`), decoded
  on the application's threads. Natively `add_point_cloud` returns a `Result`, takes its CRS through
  `own_or_built_in`, and a style's color is a `PointColor`. The web API is unchanged.
- Point clouds loaded as tasks, natively on the application's threads and in a browser on the decoding workers
  (`isard-layers::lidar::task`, the point cloud module's `runPointCloudTask`): a file's head, a hierarchy page, a
  cloud's files and a node's points downloaded through the `Fetch` port (range requests) and decoded in one place;
  their nodes uploaded at the frame's upload step, within its budget shared with the vector tiles. A `429` or `503`
  slows the cloud's requests down (the streaming's pause) instead of being asked again by the worker after the
  server's `Retry-After`; a node the server does not have (`404`) is no longer asked again. With `workers: false` the
  page loads point clouds itself. Natively the application sets where they load (`set_point_cloud_tasks`). The point
  cloud module grows to 84 KB gzipped (its downloads), the Potree module to 176 KB.

- **A point cloud cut in files has its files as nodes of its tree** (slice 21.2, decision D1): the cells of a fixed
  zoom under its root (LiDAR HD's index tiles at zoom 12, the page's `files` for each cell of zoom `minZoom`, a VPC's
  files at once), each file opened once its footprint counts on screen, then its head, pages and nodes, all traversed
  by the graphic engine's streaming (one point budget, the screen's middle first, `requestsPerSecond` its request
  limit). `maxFiles` is removed; `files(bbox, { signal })` is called for each cell, no more with the view's `center`;
  `minZoom` is the zoom of those cells (default 14) and no longer gates LiDAR HD or a VPC. The engine's
  `followPointCloudFiles` and `setPointCloudFiles(id, urls)` are one `setPointCloudFiles(id, vpc, files, minZoom)`,
  `addPointCloud` takes one URL or none. The nodes drawn are no longer held 500 ms (D2): the streaming's hysteresis
  keeps them.
- A point cloud's formats are read in `isard-layers::lidar` (feature `lidar`, with `laz` and `brotli`): the LAS header,
  the LAZ chunks, the COPC, EPT and Potree hierarchies, a node's vertices, the file's CRS to ECEF, a VPC's and LiDAR HD's
  files, the default classes and altitude ramp, moved from `legacy/crates/lidar`, which keeps its traversal until it
  moves onto the streaming. The workers' point cloud modules (`isard_points_bg.wasm`, `isard_potree_bg.wasm`) are built
  by `bindings/points` and `bindings/potree`, their exports unchanged. One ramp of colors in texels,
  `isard_data::style::ramp_texels`, for the feature layers and the points.
- `addPointCloud` no longer reads 3D Tiles: a `tileset.json` URL, or `format: '3dtiles'`, throws an error naming
  `addTiles3d`, which draws 3D Tiles points with the same `pointSize` and `maxScreenSpaceError` (as Cesium, deck.gl and
  iTowns draw them through their 3D Tiles layer). `PointCloudLayer.stats()` gives only `PointCloudStats`.

- A 3D Tiles layer is added the same way on every backend: `isard-engine`'s `Map::add_tiles3d` (with
  `tiles3d::Tiles3dOptions`) makes it and adds it, wgpu's `addTiles3d` and the native app's Metal map call it; the
  layer's style, features' colors, focus box and root box are its own methods (`set_style`, `set_feature_colors`,
  `set_focus`, `bounds`, the box about a sphere `isard-map`'s `Volume::degrees_box`), the wgpu bindings only call them.

- A raster's `{time}` is filled by the engine: `Engine.addRaster` and `setRasterSource` take the template and the time
  shown (`time`), replaced by `isard-layers::xyz::template::at_time`; the page fills the template of the tiles it
  draws itself (COGs, grids, data masks) with the same function, by the map module's internal `urlAtTime`.
- A raster layer's source (template, time, loader, polar caps) is an internal setting of the generated class
  (`setSource`, sent by `sendSource`), as its style and mask; the base's hand-written sending is gone. isard's
  generator marks a map layer's setting declared `internal` as `@internal`.

- A raster layer's PMTiles or MBTiles tiles are read by the engine, like its other tiles (its retries, blank tiles,
  decoding at `size`): in a browser through the page's archives module (`Engine.setArchiveReader`), natively by
  `isard-layers::xyz::archive` itself; the page's loader of archive tiles is gone.

- The basemaps' sea colors under their tiles and the Géoplateforme basemaps' former names read in Rust
  (`isard-layers::xyz::basemaps`), by the map module; the native app's globe takes its basemap's sea as the SDK's
  `setBasemap` does (the orthophotos' dark blue, no longer the light grey of `osm-positron`).
- The map module's functions the SDK calls for itself (the Géoplateforme's templates, the series' steps) are marked
  internal: out of the SDK's declarations and React Native's method names.

- The former 3D Tiles crate `isard-tiles3d` (`legacy/crates/tiles3d`) is gone: its last test, the characterization of
  the uploads, is `crates/domain/layers/tests/tiles3d_uploads.rs` (features `draco` and `sog`); the engine, the wgpu
  renderer and the tools take the native decoders from `isard-layers` (features `draco` and `sog`) directly.

- The map module's size budget follows its growth with the basemaps' sea and former names (#700): 49.9 KB gzipped.

- `addLines`, `addCircles` and `addFills` read files themselves: `data: { url | bytes | parts, format }`, `format` one
  of `geojson`, `kml`, `gpx`, `csv`, `topojson`, `shapefile` (`FeatureFile`; a CSV's `lon`, `lat`, `wkt`, `delimiter`,
  a TopoJSON's object or a zip's Shapefile by `name`, `crs` over the file's own). The readers are Rust's
  (`isard-data::features::formats`, by the `isard_features` module), run in a decoding worker that receives the page's
  compiled module; the layer starts empty and `whenLoaded()` resolves once its file is drawn. A zipped Shapefile is
  inflated by the browser (`DecompressionStream`) and its parts read by Rust; a `.cpg` the module does not read
  (`1251`, `KOI8-R`) is decoded by the browser's `TextDecoder`. Measured in the page under Bun (load 13–15): the
  communes of Lyon (436 KB zip) 5.9–6.7 ms against 7.8–8.3 ms for the former reader, a CSV of 200,000 rows 74 ms against
  115 ms. React's `shapefile(url)` and `gpx(url)` sources give the file to the layer. The features module grows from 58
  to 195 KB gzipped (the readers of six formats), the decoding workers by 3 KB.

- A GeoArrow table's geometry column is read in Rust (`isard-data::features::formats::geoarrow`, WKB by
  `features::formats::wkb`), by a module embedded in the package and compiled with the first table a feature layer is
  given, `isard_features` (`bindings/features`); the SDK lists the table's buffers and keeps its attributes. The same
  columns as before (`test/data/geoarrow.test.ts`), as fast for native encodings, WKB five times faster. GeoJSON is read in Rust too (`features::formats::geojson`,
  into columns in one pass, `isard-layers::feature_layers::read` converting its `crs` member's positions to Mercator),
  checked against what the feature layers give the engine today (`tests/fixtures/feature-layers.json`); the layers
  still read the objects they are given in TypeScript, `JSON.stringify` then the Rust reader being five times slower.

- Raster tiles load through the same streaming traversal as the vector tiles (`isard-graphic-engine`'s `streaming`, extended
  with tiles not served, a cap on the tiles held, coarse tiles first, nodes kept besides the view, the levels flown through skipped in a
  flight (smooth profile) and a per-source request limit halved when the server throttles, grouped in its `Policy`, all off by default); their pool and page table moved to the renderer (`renderer::pages`). The
  same tiles are asked and drawn on the recorded views; a tile of a source changed (`setTime`) now replaces its former
  image at once instead of fading in over its ancestor, and a request no longer needed is cancelled after 250 ms
  instead of 300.
- The tile matrix sets of WMTS layers and OGC API - Tiles tilesets read in Rust (`isard-layers::xyz::tile_matrix_set`,
  the tilesets' metadata by `isard-services::catalog::ogc_api::read_tileset`), by the services module: `wmtsGrid`,
  `parseWmtsGrid`, `parseTileMatrixSet`, `ogcTiles` and `ogcMapTiles` are generated from their declarations and give a
  `TileMatrixSet` (`TileGrid` its widened alias until the reprojection is ported). The same sets as before on WMTS
  capabilities, OGC's official sets and tilesets (`tests/fixtures/tile-matrix-sets.json`, recorded on the former
  readers), a degree now the exact one of the Web Mercator sphere. API changes: `wmtsGrid(url, layer, { matrixSet })`
  and `parseWmtsGrid(xml, layer, { matrixSet })` take the set in their options; `parseTileMatrixSet(json)` takes the
  JSON text, a tileset's limits applied by `ogcTiles`; `ogcMapTiles(url, { tileMatrixSet, attribution })` gives the
  layer's URL, levels, credits and grid, its other options added to them (`{ ...(await ogcMapTiles(url)), opacity }`);
  `wmtsGridOf` removed (`parseWmtsGrid` on the document, or `wmtsGrid`); a level of a `TileGrid` is a
  `TileGridMatrix` (was `TileMatrix`), `TileMatrix` the level the services module reads. The services module grows by
  39 KB gzipped.

- PMTiles archives and MBTiles files are read in Rust (`isard-layers`' `xyz::archive`, MBTiles on a SQLite reader in
  `isard-graphic-engine`), by a module of their own, `isard_archives_bg.wasm` (`bindings/archives`, about 93 KB
  gzip), loaded beside the vector tiles module with the first `pmtiles://` or `mbtiles://` file, in the basemap
  workers and in the page; a vector map without one never loads it, and the vector tiles module downloads by HTTP
  alone (`xyz::download`; natively `download_or_read` does both). `isard/vite` copies the new file. Checked against Protomaps' reader and SQLite
  (`tests/fixtures/{pmtiles,mbtiles,sqlite}.json`). The SDK no longer exports `PMTiles`, `zxyToTileId`,
  `tileIdToZxy`, `PmtilesHeader`, `PmtilesEntry`, `PmtilesTileType`, `mbtiles`, `mbtilesOf` and `Mbtiles`:
  `addPmtiles`, `addMbtiles` and `pmtiles://`/`mbtiles://` sources read the archives.

- A raster tile that failed is asked again after 1 s (doubled up to 30 s), the streaming's backoff, instead of 2 s.

- A raster tile's image is decoded through the `ImageDecode` port of `isard-system` (in a browser the response's
  `Blob` handed to `createImageBitmap`, an orthophoto's edges read by the decoding workers; natively JPEG and PNG on
  `isard_system::native::images`' threads, the 3D Tiles' and models' textures too) and copied into its slot by
  `isard-rhi`'s `Gpu::copy_image` (WebGPU's `copyExternalImageToTexture`, the pixels written natively and on Metal).
  Natively the application no longer brings an image decoder: `set_decoder` and the `Decoder` trait are replaced by
  `set_images(Images::new(threads, wake))`; without it no image is decoded (the raster tiles missing, as without a
  decoder before).
- The 3D Tiles' drawing in `isard-graphic-engine`'s renderer: the tiles in order with their stand-ins by level, their
  uniforms and draws (`renderer::tiles3d`, the tile's place and drape given as numbers by the layer), their fades
  (`renderer::fades`) and their Gaussian splats' sort and projection (`renderer::splats`). `isard-rhi` gains a compute
  pass (`Commands::compute`, `ComputePass`, `Pipelines::kernel`) on wgpu and Metal, walked by the renderer like the
  render passes (`renderer::encode::encode_dispatches`, `KernelPipelines`): the wgpu layer's own kernels and Metal's
  compute module are gone. The same pictures on both backends.
- The 3D Tiles contents read in `isard-layers` (`city::tiles3d::content` and `metadata`, features `tiles3d`,
  `instanced`, `draco`, `sog`), SOG files in `isard-graphic-engine` (`formats::sog`) and the points' and splats'
  vertices in its `renderer`, in place of `legacy/crates/tiles3d`, which keeps the fades and the
  module. `PropertyValue`, the value of a feature's property, moves to `isard-data::features`. `enu_at`: east on the
  polar axis now follows Cesium (+Y). The engine wasm stays at 961.1 KB gzipped, about the same as main.
- The 3D Tiles tileset read in `isard-layers` (`city::tiles3d::tileset`, `volume`, `implicit`): a tileset, an external
  one or an implicit subtree gives its tiles as plain values (bounding sphere and box, error, refinement, contents,
  transform), each handed to the tree as it is read (`tileset::Tiles`). The same tiles as
  before on the Bâtiments 3D root, the Lille photomesh and `CesiumGS`'s sparse implicit samples
  (`tests/fixtures/tileset-read.json`, recorded on the former reader).
- The 3D Tiles selected and loaded by the graphic engine's streaming (`isard-graphic-engine::streaming`, over
  `isard-layers`' `city::tiles3d::source`, measured by `isard-map`'s `camera::volumes`), in place of the 3D Tiles'
  own traversal and loading states: the root tileset, an external tileset and an implicit subtree are the content of a
  node whose load gives its children (`children_loaded`); the tiles refined on the way asked too (`ask_refined`), the
  siblings out of view asked ahead (`siblings`); a layer of Gaussian splats kept to its 3 M splats by priority (a
  budget of weight, `max_weight`) instead of a growing error. The same tiles drawn, standing in and asked on the
  recorded views (`tests/fixtures/tiles3d-selection.json`); `tiles3dFocusPending` now counts the finest tiles of the
  box still to load, not the coarse ones asked on the way. A tile is asked once wanted 200 ms while the camera moves,
  a request out of view cancelled after 250 ms (was 1 s), a failure asked again after 1 s doubled up to 30 s (was
  5 s), and the root tileset is asked again for good, not given up after four attempts.
- The relief's altitudes in `isard-layers` (`relief`: the levels per body and the geoid asked; `relief::altitudes`: an
  elevation tile's no-data marked and filled, its image service's mask, raised to the ellipsoid; `relief::kept`: the
  copy kept on the CPU, the altitude under a point, the ranges and tops), the former `isard-core` `relief`,
  `raster::cache` and `raster::data` removed; the camera reads the relief through one implementation
  (`relief::Exaggerated`) for the page and the native app. The same altitudes as before
  (`tests/fixtures/relief-altitudes.json`), the geoid checked against PROJ's points; `to_ellipsoid` no slower (its
  bench moved to `cargo bench -p isard-layers --bench relief`).
- What the layers over the ground read moved to the target crates (slice 14.4): their anchor and page tables over the
  relief and a draped raster in `isard-graphic-engine::renderer::overlay`, what a layer receives to prepare a frame in
  `renderer::frame::LayerFrame` (its view, its camera's numbers, the relief's pages, exaggeration and altitudes on the
  CPU, the draped raster's pages, the frame's images), the squares in view of a layer in `isard-map::camera::visible`,
  the pieces laid out by their parts over the relief in `scene::pieces` and the fills' prisms and triangle tables in
  `scene::prisms`. The core's `TilePool` is gone: a shader reads a source's pages (`renderer::pages::SourcePages`), the
  CPU the relief's kept altitudes (`isard-layers::relief::kept`). The same uniforms and squares in view as before
  (`tests/fixtures/overlay-anchors.json`, recorded on the old code).
- The relief's tiles are read in Rust, in the browser and natively (`isard-layers` `relief::{source, grid, encodings,
  dted, composed, presets}`): raw float grids, Terrarium and Terrain-RGB PNGs (decoded into pixels by the platform's
  `ImageDecode::decode_pixels`, the page's decoding workers in a browser), DTED cells, composed reliefs and the named
  models (IGN, Terrain Tiles, NASA's Moon and Mars). The engine's `setTerrain(options, exaggeration, loaders)` takes the
  relief's options as JSON and returns its credits; only a COG stays read by the page until the reprojection is ported.
  The TypeScript loaders (`relief/{terrain,dted,dted-relief,composed}.ts`), the basemap workers' `heights` job and the
  hosts' `fetch_heights` are removed; the native application sets its relief through the same options.
- The ground is a pass of the graphic engine's renderer (slice 14.3): `isard-graphic-engine::renderer::ground` records
  the draws of a stack of raster sources and of the relief alone, their instances and uniforms, their lists and the
  relief round a viewshed's observers, over Web Mercator tiles given (`pages::Tile`) and a `GroundView`; the grid its
  tiles are drawn as is `scene::tile_grid`. The tiles of the ground drawn alone are streamed by the view as a raster's
  (`isard-layers::xyz::ground::GroundTiles`, `graphic-engine::streaming` over a quadtree with no content) instead of
  the former selection: the same tiles, in the same order, for fresh views, pans, zooms across a level's threshold, the
  relief's tops arriving and the pitch changing (`tests/fixtures/ground-tiles-in-view.json`), and the same draws
  (`ground-draws.json`), both recorded on the old code; the tree is walked again only when the view (its matrix,
  center and scale) or the relief's tops change, where the former selection walked it every frame. The relief's tiles
  are chosen at its own step in `isard-layers::relief::source::tiles`, and the camera follows the relief through one
  function for the page and the native app (`isard_engine::map::follow_camera`). `isard_scene::ground` and `isard_core::mesh::tile_grid` are removed.
- The feature layers' tables on the GPU (each feature's style, value and visibility, the ramp, the layer's uniforms)
  moved to the graphic engine (`isard-graphic-engine::renderer::feature_tables`, `FeatureTables`, with the floats per
  feature and the texels each layer keeps), their layer-wide style and zoom stops to `isard-data::style::layer`, and
  the circles' points sorted by grid square to `scene::sorted_points`; the lines, circles, fills, volumes, extrusions
  and vector tiles of the former base read them there. The circle, line and fill layers themselves (their geometry
  on the GPU, their squares in view, their draw list each frame, a fill's prisms over the relief and its picking)
  moved from the former scene to `isard-layers::feature_layers::{circles, lines, fills}`. A line layer sorts its
  pieces by their parts over the relief itself, on every backend: the pass is a draw of `Material::LineParts` off the
  frame (`isard-graphic-engine::renderer::parts`, formerly WebGPU calls of the page's engine), its target and the
  pieces read back through the GPU's memory (`isard-rhi`'s `Gpu::read`, and `Gpu::read_buffer`, new; on wgpu an
  `Ids` target can be copied out). The vector tiles' layer sorts its tiles' line pieces the same way
  (`Material::LineParts { tiles: true }`, a list of its own off the frame), on Metal too; the former WebGPU pass and
  its pipeline are gone. The same draw lists as before
  (`tests/fixtures/feature-draws.json`, recorded on the former layers).
- The style of the lines, circles, fills, volumes and buildings is evaluated in Rust (`isard_layers::feature_layers::style`): each value a constant, zoom stops, a MapLibre expression (the evaluator tested against MapLibre) or what the application's function gave for each feature; the filter, the features' dates against the map's time and the ramp too. The engine takes the style as JSON (`styleFeatures`), the properties when it reads them (`setFeatureProperties`) and the map's time (`setFeatureTime`); `setFeatureStyle`, `setFeatureMask`, `setFeatureRamp` and `setFeatureLayer` are gone from the engine's JavaScript API, and `style/floats.ts` with them. An interpolated color in an expression is now MapLibre's, no longer rounded to bytes.
- `RasterLayer` and `map.addRaster` are declared in Rust (`isard_layers::xyz::api`) and generated
  (`cartography/raster.api.ts`) over a hand-written base (`cartography/raster.ts`: where the tiles come from, the map's
  time followed, a mask's tiles). `RasterOptions`, `RasterStyle`, `RasterTime` and the new `BlankTile` come from the
  generated files. `setStyle` and `setMask` gain their getters `getStyle()` and `getMask()`. A layer whose options give a
  `pmtiles://` or `mbtiles://` URL is read by the same loader as before, now in `raster.ts`; `raster-source.ts` and
  `pmtilesRasterLoader` are gone. wasm-facade's isard plugin gains, for a map layer, a hand-written `base` class, its
  creation's `values` made by that base each time, a `credits` option, the `types` its options name, a `merge` setting
  (the setter takes some fields, the others kept) and a `companion` of a setting called on the layer itself.
- `map.addPmtiles` and `map.addMbtiles` are declared in Rust and generated (`map.api.ts`); what a file is added as
  (vector tiles or images, its levels, its credits as text, the plain style of its layers) is read in Rust
  (`isard_layers::xyz::archive::layer`, the archives module's `archiveLayer`). Both take `ArchiveOptions`, which
  replaces `PmtilesOptions` and `MbtilesOptions`. `basicStyle` is made in Rust (`vector_tiles::basic_style`) and is now
  asynchronous (`await basicStyle(source, layers)`): it loads the archives module first. `pmtileslayer.ts` and
  `plainText` are gone. A map layer's setting that may be undefined (a raster's `mask`) is no longer sent to the engine
  on creation when it is unset. The wasm-facade extractor 0.4.1 reads the engine's exports under
  `cfg_attr(target_arch = "wasm32", wasm_bindgen(…))`, so the raster calls' export shims are gone.
- The Géoplateforme's raster templates and basemaps are Rust's (`isard_layers::xyz::geoplateforme`): `geoplateformeWmts`
  and `geoplateformeWms` take their URL and the levels of a known tile matrix set from the map module
  (`geoplateformeWmtsTemplate`, `geoplateformeWmsTemplate`, `geoplateformeMatrixSet`), the basemaps `ign-plan`,
  `ign-plan-grey`, `ign-ortho` and the hillshade theirs (`rasterBasemapTemplate`, `rasterBasemapLook`); the same URLs as
  before. The native app's basemap (wgpu and Metal) is the same preset, its own WMTS template gone. `BASEMAPS` and
  `HILLSHADE` are gone from `basemaps.ts`; the map module grows by the templates (`bindings/map` on `isard-layers`).
- `map.followWfs` follows its WFS in Rust: the engine chooses the view's tiles at the level followed, the nearest
  first, keeps, cancels and lets go of them (`isard-layers::feature_layers::follow`, on the graphic engine's
  streaming), the page downloads them with its request rules and the features module reads each tile's GeoJSON and
  gathers the tiles shown into the layer's columns, one feature once by its id (`FollowedTiles`). A request left
  behind is cancelled after 250 ms, as the rasters' and vector tiles'. API changes: the follow's `data` getter is
  removed, the features drawn are the layer's (`layer.features`, an extrusion layer's `properties()`);
  `FollowedWfs` is no longer generic; `followWfs` takes a fill, line, circle or extrusion layer (`FollowedLayer`,
  in place of `FeatureDataLayer`); the engine's `vectorTilesInView` is removed.
- `geoplateformeWfs` and `ogcFeatures` are built in Rust (`isard-layers::feature_layers::sources::{wfs,
  ogc_features}`, by the services module): their requests and paging written there, the pages gathered by the page;
  the same GeoJSON result. `OgcFeaturesOptions` is removed (the options written inline).
- Natively, a 3D Tiles layer's contents (its tiles, its external tilesets and implicit subtrees) are downloaded and
  decoded as tasks on the application's threads (`isard-layers::city::tiles3d::task`, through the `Fetch` and `Tasks`
  ports) instead of on the frame's thread; the task tells a tileset from a tile by its bytes, and inflates a tile's SPZ
  streams with `flate2`. The application gives the threads (`Engine::set_tiles3d_tasks`, the Metal map's
  `tiles3d_tasks`): without them a 3D Tiles layer stays empty, said once. A SOG file of splats now loads natively too.
  A tile asked again after a failure is no longer fetched past the cache natively (the application's cache keeps no
  failure). `content::decode_here` is now `tiles3d::task::decode`; a model's and a tile's words
  (`gltf::Mesh::to_words`) carry their points and splats.
- In a browser, a 3D Tiles layer's contents are loaded by the same tasks on the decoding workers (or in the page with
  `workers: false`): the 3D Tiles module is now `bindings/tiles3d` (and the SOG module `bindings/sog`), which
  downloads a content through the `Fetch` port with the page's request rules (`downloadTiles3dContent`), runs its task
  (`runTiles3dTask`, the SPZ streams inflated by `flate2` instead of the browser's `DecompressionStream`) and hands
  the engine its words and the tile's images prepared apart (decoded, compressed in BC1 or ETC1, or KTX2 transcoded,
  in the worker as before) through `Engine.setTiles3dTasks`, `tiles3dArrived` and `tiles3dFailed`. The tile's vertices
  are quantized, its points and splats laid out, as it is uploaded on the page (`tile_content`, as natively) rather than
  in the worker; its features' properties become JavaScript objects only when asked (`tiles3dFeature`, `tiles3dFind`,
  `setTiles3dFeatureColors`). The workers' `load` job of 3D Tiles, `TileLoader.load`, `decodeTile`, `spzRequests`, the
  page's own decoding of a tile without workers and the JS reading of a decoded tile (`gpu/web.rs`) are gone. The
  `Fetch` port's `Request` gains `reload` (the browser's `cache: 'reload'`, ignored natively): a tile asked again after
  a failure still bypasses the HTTP cache in a browser. A model layer's glTF binary is read by `decodeModel` into a
  mesh in words with its images prepared (`modelArrived(id, words, images)`); a COLLADA document's images are decoded
  through the `ImageDecode` port. COPC's, EPT's and VPC's files are downloaded in a browser through the `Fetch` port.
- `setTerrain`, `elevationAt` and the relief's options (`TerrainOptions`, `TerrainSource`, `TerrainModel`,
  `TerrainEncoding`, `TerrainFormat`, `TerrainMode`) are declared in Rust (`isard-layers::relief::api`,
  `relief::presets`) and generated into the TypeScript facade, Python (`set_terrain`, `elevation_at`) and React Native.
  The engine reads the whole value `setTerrain` takes, its exaggeration included (`isard_engine::map::Map::set_terrain`,
  one function for the page and the native application). `TerrainOptions` now extends `TerrainSource`;
  `setTerrain(undefined)` turns the relief off, as `false` does.
- The 3D Tiles layer is declared in Rust (`isard-layers::city::tiles3d::api`) and generated (`city/tiles3d.api.ts`):
  `addTiles3d` and `Tiles3dOptions`, `setStyle`, `setFacades`, `setDrape`, `find`, `stats`, and its waits on the engine
  `refine` and `bounds` (a new wasm-facade pattern of isard's: a method asking the engine again until a state is
  reached, past its timeout rejected with the method's name). `Tiles3dStyle` is in `types.api.ts`. Its compressed
  textures are an argument of the engine's `addTiles3d` (`setTiles3dCompressTextures` removed).
- `addSplats` and `SplatsOptions` are declared in Rust (`isard-layers::city::splats::api`) and generated with the 3D
  Tiles layer they make (a new wasm-facade pattern of isard's: another map method adding a map layer's class from other
  options, `adds`). The engine places the file: the engine's `addTiles3d` takes the placement as JSON (`splats`), makes
  the tileset of one tile (`city::splats`) and reads it from memory, no `data:` URL. `lidar/splats.ts` is gone.
- The IGN's Bâtiments 3D ready-made, `batiments3d()` and `BATIMENTS_3D_URL`, are declared in Rust
  (`isard-layers::city::tiles3d::api`, `Batiments3d`) and generated into `city/tiles3d.api.ts` (a new wasm-facade
  pattern of isard's: a map layer's options ready-made, `preset`); `isard` and `isard/geoplateforme` export them as
  before.
- The feature layers' API is declared in Rust (`isard_layers::feature_layers::api`, moved from the engine's
  `public/features.rs`, now deleted) and generated: what every feature layer does (`setData`, `setStyle`, `setValues`,
  `setFilter`, `setVisible`, `whenLoaded`, `featureAt`, `features`, `toGeoJson`) is the generated abstract
  `FeatureLayer`, over the hand-written `FeatureLayerBase` (the data as the page keeps it, the style sent to the
  engine). New getters `getStyle()` and `getValues()`. `layer.features` is now a method, `layer.features()`, and its array is no longer read-only.
- The data a feature layer takes (`FeatureLayerData`: GeoJSON, a GeoArrow table or a file) and a file's options
  (`FeatureFile`, `FeatureFileFormat`, in `data/files.api.ts`, which the decoding workers read) are declared in Rust
  and generated; `map.followWfs` and its `FollowWfsOptions` too. isard's generator writes a union of types (its
  variants' `ts`, `generics`), a declared type in a module of its own (`file`), a map method's type parameters, and an
  optional field of a generated object as possibly undefined, as the hand-written ones.
- A point cloud's points and their Eye-Dome Lighting drawn by the graphic engine's renderer (`renderer::points`, `renderer::edl`: one EDL per layer that asks for it); a point picked is numbered by `renderer::picking` as the frame drew it, its hit naming its node and its index there (`pointCloudPoint(id, index, node)`), so that a node loaded or dropped before the answer no longer names another point.
- `npx isard-assets` is now `isard assets`, a command of isard's command line (`cargo install --path apps/tools`):
  the same folder (web-ifc, the fonts, the known styles and their sprites) and the same options (`--base`, `--only`,
  `--last-code`), the styles' list read from the one data file of the known styles. The npm package no longer has a
  `bin`. The command line itself moved from `legacy/crates/tools` to `apps/tools`, an application beside
  `isard-native`; `isard tiles` shows the tiles the ground streams (`GroundTiles`), as the map draws them, the most
  wanted first, in place of the former selection and its priorities.
- The labels' placement is in `isard-layers::labels::placement` (slice 16.2: where each label lands on screen, along
  its line or curved, which of its parts fit, its fading), their boxes tested in one grid by
  `isard-graphic-engine::renderer::collisions::BoxGrid`, `FADE_MS` beside `PLACE_STEP_MS` in `renderer::frame`;
  characterized first on recorded views (`tests/fixtures/label-placement.json`). The benchmarks `collision 5k labels`
  and `label placement 5k` are `isard-layers`' (`--bench labels`). `isard-core`'s `cartography::symbols` is gone.
- The labels' glyph ranges are read in `isard-layers::labels::glyphs` (slice 16.1), tested against MapLibre's reading
  (`tests/glyphs.rs`), and a text is shaped by `isard-graphic-engine::scene::text`; the native application's labels
  call them. `isard-core`'s `cartography::glyphs` is gone.
- **The point cloud layer's API is declared in Rust and generated** (slice 21.5b): `addPointCloud`'s options, its style
  (`isard-layers::lidar::style::PointCloudStyle`, read by the engine: a malformed style, a color that is not a CSS
  color, throws at `addPointCloud` or `setStyle`), `lidarHd` and `vpcFiles` (`lidar/pointclouds.api.ts`). Direct API
  changes: `vpcFiles(vpc, options)` returns the layer's options, `addPointCloud(vpcFiles(x))` (it gave `files`); the
  `format` option is removed (the engine tells the format by the URL) and so are the layer's `url`, `format` and
  `options` properties; `featureAt(index, node)` returns a GeoJSON Feature (a Point, the point's attributes as
  properties), `node` the hit's (`FeatureHit.node`, given for vector tiles and point clouds); `CLASSIFICATIONS` and
  `ELEVATION_RAMP` are no longer exported (the default classes and ramp are the engine's). The engine reads the files
  itself (`addPointCloud(url, files, minZoom, crs, …)`; `setPointCloudFiles` and `pointCloudFiles` are gone), the
  page's CRS through `pageCrs`.
- The wind through a city's streets is a layer of the map, generated from Rust (`isard_layers::fields::street_wind`,
  `weather/street-wind.api.ts`): `map.addStreetWind({ styleUrl, layers, wind, size, cell, iterations, minZoom, ... })`
  in place of `vectorTiles().streetWind(...)`. It takes the URL of the basemap's style (`styleUrl`: its first vector source holds
  the buildings) and the tiles' layers by name (default `building` and `bati_surf`) instead of a filter of style
  layers; `computed` gives way to the layer's `ready`; `<StreetWind>` in React is `<Layer type="streetWind">` and no
  longer sits under a `<VectorTiles>`. Its square follows the view in the engine and is solved on a decoding worker
  through the `Tasks` port (the style and tiles downloaded and read there by `vector_tiles::mvt`); the basemap
  workers' `street` job and `weather/worker/street.ts`, `cartography/vectortiles/street-wind.ts` are gone.
- The flow layer is generated from Rust (`isard_layers::fields::api`, `weather/flow.api.ts`) and its fields are read at
  its time in the engine (`fields::layer`): the two hours around the time, their mix, a field sent to the GPU only once.
  The map steps a layer that plays in each frame it draws, in place of the page's own animation loop. API changes:
  `play()`, `pause()` and the `playing` property give way to `setPlaying(playing)` and `getPlaying()`; `field` and
  `setField` to `fields` and `setFields`, which take a field alone too; `windFields` and `windAt` are the map's
  (`map.windFields(grids, which)`, `map.windAt(fields, time, lonLat)`, computed by `fields::wind`);
  `flowFieldFromImage` and `flowFieldsFromImage` are `map.flowFieldsFromImage(url, { bounds, u, v, count })` (its
  pixels read by `fields::image`). `Grid`, `FlowField`, `TimedField`, `FlowStyle`, `WindComponents` and `ImageFields`
  are generated from their Rust declarations. `clock`, `setClock` follow the map's time as before.
- The weather's readers moved to the target: GRIB2, CCSDS and classic NetCDF in `isard-layers`' `fields` (feature
  `fields`), the grid in `isard-data`'s `grids`, the wind through a city's streets in the new crate `isard-analysis`
  (`street_wind`); the grid module `isard_grid_bg.wasm` is built by `bindings/fields`, its file and functions
  unchanged. `isard inspect` and the `grid` fuzz target read with them. The flows' particles are
  `isard-graphic-engine`'s `scene::flow`, their trails `renderer::flow`, their layer `isard-layers`' `fields::flow`
  (what the camera sees given to the particles as values): `legacy/crates/weather` is gone.
- `map.readGrids` is generated from Rust and its file read as a task (`isard-layers::fields::task`), on the decoding
  workers through the `Tasks` and `Fetch` ports (the grid module's `runGridsTask`, the page's request rules), its grids
  given back as words; the basemap workers' `grids` job is gone. Its API is unchanged. The native application shows
  the wind on Metal too (`isard-native --backend metal --wind <file>`).
- The extrusion and volume layers declared in Rust (`isard_layers::city::{extrusion,volumes}::api`) and generated:
  `ExtrusionLayer`, `VolumeLayer`, their styles and options, `map.addExtrusions`/`addVolumes`, React's `<Extrusions>`
  and `<Volumes>`, Python's `add_extrusions`/`add_volumes`; their hand-written bases keep the tiles and the volumes'
  shapes. `addExtrusions` takes its options object (`addExtrusions({})`), `ExtrusionLayer.tileKeys` is a method
  (`tileKeys()`), the `AltitudeReference` type is gone (`'ground' | 'sea'`).
- The volumes' shapes are made and tested in Rust (`isard-layers::city::volumes::shapes`): a point's circle, a
  line's corridor, which volumes hold a point (`VolumeLayer.at`) and the stretches of a track in them (`along`); the
  page hands the engine its features in longitudes and latitudes with each one's radius and width. `circleRing` reads
  the engine's circle. `volumeShapes` is no longer exported.
- An extrusion layer's roofs (`roof`, `roofHeight`) are read by the engine from the style's names
  (`isard-layers::city::roof_of_style`), and the metres per Mercator unit of a batch computed there: `city/roofs.ts`
  is gone. `RoofMode` is declared in Rust (`isard-layers::city::RoofMode`) and generated.
- The defaults of the trees, street lamps and furniture of a vector basemap (near radius, most per tile and drawn,
  smallest zoom, the lamps' spacing and light) are written once in Rust (`isard-layers::city::placed::layer::
  PlacedDefaults`, `LAMP_SPACING`, `models::LAMP_LIGHT`), read by the page and the native application.
- The trees, street lamps and furniture of a vector basemap (`VectorTiles.trees`, `lamps`, `furniture`) are a layer of
  the engine (`isard-layers::city::placed::layer`): the engine follows the tiles around the view and starts a task per
  tile (the `Tasks` port: in a browser the basemap worker of the tile, through one `place` job in place of the
  `trees`, `lamps` and `furniture` jobs), then chooses the instances drawn (all of them near the ground under the
  camera, fewer and fewer by rank past it) in Rust instead of the page. The tiles asked are the nearest to the view's
  center within the view's bounds. `addTrees` scales and turns its trees in Rust (`placed::trees::standing`); the
  trees' default layers and spacing (`isWoodland`, `treeSpacing`) and a lamp's head are read from the engine. The
  options and the layers returned are unchanged. The native application places them too (`isard-native --trees
  --lamps --furniture`, on wgpu and on Metal), its threads running the same task (`placed::layer::run`).
- A vector basemap's labels (`VectorTiles.labels()`) are made by the workers' vector tiles module
  (`isard-layers::labels::tile`): their texts shaped and their icons laid out from the sprite's
  index in Rust, the glyph ranges they lack fetched by the module, each tile's glyph bitmaps sent with its labels and
  placed in the map's glyph atlas by the page. A tile's labels come from the same task as its drawn layers
  (`runVectorTileTask`, one decode, as MapLibre's worker tile); labels over a ground the source does not draw ask the
  tiles of the view's zoom under a labels-only style (past the source's deepest level, each cut from its tile there).
  The page no longer shapes them: the TypeScript `labels` job (`cartography/worker/labels.ts`) is gone. `VectorTiles.labels()` returns a `SymbolLayer` without features; the types
  `LabelCandidate`, `CandidateIcon` and `CandidateOverlap` are no longer exported.
- `addSymbols`, its options, its style and `SymbolLayer` are declared in Rust (`isard-layers::labels::api`) and
  generated by wasm-facade (`cartography/symbols.api.ts`), as the other feature layers: `SymbolLayer.getStyle()` is new,
  `features` is a method (`layer.features()`, as the lines', circles' and fills'), and the symbols are part of the
  declared feature layers' tables (`map.add({ type: 'symbols' })`, React's `<Layer type="symbols">`, Python's
  `add_symbols`). A change of the layer's opacity, zooms, visibility or occlusion alone no longer shapes its labels
  again. `Overlap` is exported from the generated types. The internal `setGroups` is gone (nothing used it since the
  vector basemaps' labels are made by their tiles' task). The generator writes a layer's own settings and the methods
  setting one of their fields over a hand-written base that is not a `FeatureLayer`.
- The labels' glyph and icon atlases are packed by the renderer (`isard_graphic_engine::renderer::glyph_atlas`), the
  same on the web and natively: the page gives a range's glyph bitmaps or an icon's pixels to the engine
  (`addGlyphs`, `addIcon`), which packs them, writes the rows changed to the GPU and says where; after a GPU loss the
  new engine takes the atlases of the one lost (`takeAtlases`, `adoptAtlases`), the places given so far staying valid.
  The page's atlases (`symbol-atlases.ts`, the packing of `Glyphs` and `Icons`) and the engine calls `setGlyphPages`,
  `updateGlyphPage`, `setGlyphAtlas`, `updateGlyphAtlas`, `setIconAtlas`, `updateIconAtlas` are gone; the native
  app's labels give their glyphs to the same atlas.
- A vector tile's labels are moved to their places in the map's atlases by the engine (`placeTileLabels`,
  `isard_layers::labels::tile::in_atlases`): one call packs the tile's glyphs and moves its quads, where the page
  matched each quad to the places `addGlyphs` gave back.
- The symbol layer without a GPU (its labels' quads, the tables its shader reads, its style) is the target's
  (`isard-layers::labels::layer`), the same on the web and natively; `isard-scene`'s `cartography::symbols` and the
  map's `set_symbols`, `set_symbol_layer` are gone (the engines call the layer). The placement of the symbol layers in
  each frame stays the engine's (`isard_engine::symbols::Placement`) until the map's layers move.
- The images in the scene drawn on Metal too: `isard-metal` draws the lists of
  `isard-graphic-engine::renderer::projections` (a photo on a quad, an image thrown from a camera with its depth of the
  scene, a panorama), compared image by image with wgpu by the picture `projections` (`renderers/wgpu/data/native`).
  Metal's memory makes a still picture's mipmaps (`Gpu::picture`) and copies an image of any width (`copy_image`). A
  panorama's and a projector's numbers of a frame are made once, in `isard-layers::imagery` (`Settings::frame`,
  `Projector::frame`); the wgpu engine takes an image in the scene natively (`set_scene_image_frame` with decoded
  pixels).
- `map.addPanoramas` returns the panoramas at once, declared in Rust and generated like the other layers: a vehicle's
  panoramas are in `list` once `ready` resolves (`show`, `enter` and `go` wait for their files themselves), 360°
  photos at once; `PanoramaOptions` is one type (`CalibratedPanoramaOptions` and `PhotoPanoramaOptions` are gone). The
  panoramas are one layer of the engine, shown again in a new one like the others.
- Panoramax is read in Rust (`isard-layers::imagery::panoramax`, through a Panoramax module of its own, embedded and
  compiled at the first Panoramax call, and the page's request rules): `panoramaxSequence(sequence, { api, max,
  around })` only (the `(sequence, apiUrl, max)` form is gone), and `PANORAMAX_API` is no longer exported
  (`panoramaxStyle()` and the functions default to the IGN's instance). `panoramaxStyle()` compiles no module.
- What the labels' move to Rust left without a caller is gone: the page's style helpers `text`, `zoomStops`,
  `zoomOnly`, `labelFont`, `styleFonts`, `isBuildings` and `isPolygonLayer` (the engine reads a label's text, font and
  zoom stops in `isard-layers`; `isard assets` now names fonts with `labels::candidates::label_font`), and the
  engine's `addGlyphs` export (the page's labels take their glyphs from the engine's glyph ranges; the native picture
  test still fills the atlas through `Engine::add_glyphs`). The native app sets its labels' style as a `SymbolStyle`
  rather than eight positional values.
- The raster layers draped on the ground are composed into a page a tile (`isard-graphic-engine`'s
  `renderer::draping`), off the frame and only when what a tile shows changes, then the ground reads one page a tile:
  the cost of a fragment of the ground no longer grows with the number of layers. Consecutive layers shown in the same
  columns of the canvas make one draw of the ground whatever their number; past four layers the ground was drawn twice,
  the second over other tiles, which fought the first in depth over the relief (streaks): gone.
  The composed pages have their mipmaps, computed after the frame's compositions all at once (one dispatch a level on
  wgpu, the blit encoder on Metal): a group's layers seen from afar fade to their mean color instead of shimmering, as
  a single layer still reads its own pool at its only level. The ground reads a page one level sharper than the screen's
  derivatives give: its first level down to two texels a pixel, as sharp as before, the smaller ones past that, towards
  the horizon. At most 64 pages are composed again a frame (a burst of
  tiles arriving, an opacity dragged), the others a frame or a few later; a new page is composed at once. The models'
  and pictures' mipmaps on wgpu are computed the same way (compute instead of a render pass a level).
- A model layer's instances are culled by blocks of neighbours, and a view that moves writes nothing to the GPU. The
  instances are written once, block after block of 256 neighbours along the Z curve of their feet
  (`isard_layers::city::models::blocks::InstanceBlocks`, in place of `InstanceSpheres`), each with its index among
  the layer's instances (which the picking gives back: the buffer's order is no longer theirs); a view tests the
  blocks' boxes and the draws read the runs of the buffer its blocks hold, one draw per primitive, part and run, the
  picking drawn at the camera's runs only. Until now every view change tested each instance and wrote those kept
  again after the others, once for the camera and once for the camera or the sun (the buffer three times the
  instances). On 100,000 trees seen tilted (`cargo bench -p isard-layers --bench models`, under load): a view change
  from 1.05 ms and 6.5 MB written (13 MB with a sun) to 20 µs and nothing written, 10 runs drawn, 15 % more
  instances than those in view (whole blocks); the buffer a third of what it was. Instances spread over more than a
  sixteenth of the world in one block (a few planes around the globe) are always drawn. On wgpu and Metal alike: the
  draw list carries the runs.
- A drone video's KLV metadata is read once, by the engine: `addVideo`'s `klv` bytes (or a URL's, once downloaded) go
  to it as they are (`setKlvBytes`), and `video.getPackets()` asks it for the packets it read. The packets no longer
  cross from the imagery module to the page and from the page to the engine as JSON, and a drone video no longer
  compiles the imagery module. `klv` no longer takes packets already read (`parseKlv`'s); `setPackets` is gone.
- A projector's depth (a photo or a video thrown from a camera) is drawn from the same lists on wgpu and on Metal: the
  relief round the projectors, loaded for them wherever the view is, is a list of the frame's walk
  (`SceneImages::observed_relief`) drawn in place of the camera's relief. The native app on Metal now loads that relief
  too, so a projector off screen hides behind the hills it does not see, as on the web.
- Rasters in another grid (the Géoplateforme's Lambert-93 WMTS, tiles in longitudes and latitudes, a WMS in its own
  CRS, a COG, a GeoPackage's or a NITF's tiles) are planned in Rust, `isard_layers::xyz::reprojection`: which source
  tiles each Web Mercator tile and polar cap draws from, and where 17 × 17 of its points fall in their mosaic, the
  points projected by the geodesy module (the CRSs an application registers or computes itself included). The same
  plans as before (`tests/fixtures/reprojection-plans.json`, recorded from the former planner in TypeScript); the
  page's loader asks a module of their own for them (`isard_reprojection`, embedded in the package and compiled with
  the first raster of another grid, so that the map module every map compiles stays as small), until the engine plans
  its tiles itself. The former drawing of a raster
  in a projected view's own grid (`isard-core`'s `cartography::grid` and `window`), unused, is gone.
- The scale bar's length, width and text are computed in Rust by the new crate `isard-widgets` (`scale`), through the
  map module (`scaleBar`, `lengthLabel`, `roundLength`); its round length is the coordinate grids' too
  (`isard_map::camera::scale`), written once. `roundLength` and `lengthLabel` keep their names and results. The time
  control's notch is the map's `stepAtOrBefore`, no longer a copy of it.
- The coordinates control's text is written in Rust (`isard_widgets::coordinates`, through the geodesy texts module,
  which a CRS has compiled at the page's idle): its numbers by `isard_geodesy::coordinate_text`, the same writing as
  the CRS grids' labels, UTM by `isard_geodesy::mgrs::utm_text`. Same texts as before, except a position the CRS
  cannot convert (Web Mercator's infinities), now a dash with nothing to copy instead of `∞`.
- The minimap's view (the map's centre a few levels out, flat and north up) and the outline of what the map shows are
  computed in Rust (`isard_widgets::minimap`, through the map module); the control keeps the second map and its click.
- The web's rasters of another grid (a WMTS in Lambert-93, a WMS in another CRS, `grid: 'equirectangular'`, a
  GeoPackage's tiles) and their polar caps are planned by the engine, as natively: `addRaster`'s `grid` is the
  generated `TileMatrixSet` (`RasterGrid`), sent to the engine with the page's CRS conversions; its source tiles are
  fetched together and decoded at the size their plan gives them (a WMS answering at another size is resized). The
  page's cap loaders are gone (`gridCaps`, `host::CapLoader`). `TileGrid`, `TileGridMatrix` and `lambert93Grid` are no
  longer exported: the Géoplateforme's Lambert-93 sets are read in Rust (`geoplateformeGrid`);
  `GeoPackage.grid(table)` gives `{ grid, crs }`. COGs and NITF images are still planned by the page (slices 13.4,
  13.6). The engine keeps the last 96 decoded source tiles of such a raster for its neighbouring tiles
  (`SOURCE_IMAGES`), a download shared by the tiles waiting for it: a 1920 × 1080 view of `lambert93` decodes 70
  source tiles, as the page's worker did, not 216. A raster the engine plans from another grid can neither be masked
  by data on the map nor mask another raster yet (until the engine draws the masks): `addRaster` and `setMask` throw.
- A raster tile of another grid, and a polar cap, are drawn by the GPU from the mosaic of their source images
  (`Material::RasterReprojection`, `isard_scene::raster::mask::Job::Reproject`): the 16 × 16 cells of the plan's mesh
  drawn into the tile's slot of the pool, each pixel blending the four mosaic pixels around its place by their alpha,
  as the CPU did. The workers only fetch the sources and lay them side by side (no more reading back the mosaic and
  sampling 65,536 pixels a tile in JavaScript); the CPU sampling stays only for a tile the page itself reads (a data
  mask, a raster masking another). The polar caps are a target of the engine's memory, drawn the same way.
- `GeoMap.setViewshed` is generated from its Rust declaration, as `setClipVolume` is, and the engine reads the
  observers itself (`isard-analysis`'s `ViewshedOptions`, `Settings::from_json`): `analysis/viewshed.ts` is gone, and
  the engine's `clearViewshed` with it (`setViewshed(undefined)`). A color that is not a CSS color now throws; the
  messages of an observer without its position are the engine's (an `Error`, it was a `TypeError`). The analysis
  declares a frame's passes as plain data (`Settings::frame`) and draws nothing; the wgpu engine's own viewshed
  (pipelines, groups, 814 lines) is deleted.
- The basemap workers no longer load the geodesy module nor register the page's CRSs (the messages `geodesy` and
  `crs`, the module's `registerCrsDefinitions` and `isComputedCrs`): nothing in a worker has used them since the
  reprojected rasters and the vector tiles of another grid are made in Rust. A basemap worker is 1.8 KB smaller
  gzipped, the geodesy module 3.1 KB.
- The package's entry (`index.ts`) is written by `bun run api` from the generated files' public names: a class or a
  type declared in Rust is exported without a line of TypeScript; the hand-written web host's names are in
  `index.hand-written.ts`. `Collisions`, `Gestures`, `FollowOptions`, `BodyOptions`, `AtmosphereOptions`,
  `LoadingMode` and `Quality` are declared in Rust (`isard_map`'s `navigation::api` and `map::api`): their optional
  fields take `undefined` too, as the other generated options do (an option given `undefined` keeps its default), and
  `GeoMap.getGestures()` answers `Filled<Gestures>` (new: every option given) in place of `Required<Gestures>`.
- The public surface of the packages is frozen: `tests/fixtures/public-surface.json` (each entry of `isard`: names,
  types, members; its subpaths; `<isard-map>`'s attributes; `bun scripts/test/public-surface.ts` records it) and
  `public-surface-python.json` (`isard-map`); a test fails on any difference not recorded.
- A layer has one contract, `isard_map::map::layer::Layer` (Rust only): its update before a frame (`update`, given
  the frame and the map's budgets), its lists (`list`, `stages`, `dispatches`), what the map's memory budget asks it
  (`held`, `unloadable`, `unload`) and what it tells of itself. The legacy engine's `LayerState` and `SceneLayer` are
  gone (`isard_engine::layer` keeps `DynLayer` and `delegate_state!`), each layer of `isard-layers` implements the
  trait in its own module, and the trait moved from `isard_map::map::layers` (which keeps `Layers` and `Rank`); an
  implementation names the relief's altitudes it reads (`type Altitudes`). `SceneLayer::prepare` and
  `prepare_loading` are one `update(frame, loading)` (`FrameLoading::alone` for a layer drawn without a map);
  `list` gives `None` for a layer its host draws itself. `Map::add_point_cloud` of the legacy engine takes how its
  host holds the layer (`hold`) instead of a `From` implementation.
- The budgets the layers share are the graphic engine's (`isard_graphic_engine::streaming::budgets`: `Memory`,
  `Unloadable`, `over_budget`, `Resident`, `LoadingProfile`, `MEMORY_BUDGET`, `MIN_TILES_BUDGET`, `tiles_budget`),
  no longer `isard_core::loading`, `isard_engine::loading` and `isard_engine::map`'s constants; what the map tells
  its layers before a frame (`FrameLoading`) and the tiles it unloads past its budget (`keep_to_budget`) are
  `isard_map::map::update`. Nothing changes for a page or an application: same numbers, same order of unloading.
- `GeoMapOptions`, the projections (`Projection`, `ConicProjection`, `TransverseProjection`, `PolarProjection`),
  `CelestialBody`, `Basemap`, `BasemapName`, `Point`, `MapEvents`, `MapPointerEvent`, `MapHoverFeatureEvent`,
  `PhotoOptions`, `FeatureTime`, `FeatureColor`, `RasterGrid` and `PngEncoding` are declared in Rust (`isard_map`'s
  `map::api` and `navigation::api`, `isard_layers`' `imagery::api`, `xyz::api`, `relief::api`, `city::tiles3d::api`,
  `feature_layers::style`). The optional fields of `GeoMapOptions` (and so `<IsardMap>`'s props), `PhotoOptions` and
  `FeatureTime` take `undefined` too. Four types the public ones are made of are exported by name: `GeoMapSettings`
  (what `GeoMapOptions` extends), `ClipVolumeBase` (what `ClipBox`, `ClipCylinder` and `ClipPolygon` extend),
  `FeatureLayerType` and `FeatureLayerHandles` (the declared feature layers' types and handles). The names the
  generated files keep for the SDK are marked `internal` in their Rust declarations in place of a list in the
  entry's generator.
- The entries `isard/projections`, `isard/formats`, `isard/geoplateforme` and `isard/military` are written by
  `bun run api` too: a Rust declaration says the entry it belongs to (`entry = "projections"`), `defense/` is
  `isard/military` whole; what they export of the hand-written host is in `<entry>.hand-written.ts`. Their exports are
  unchanged.
- The map's scene settings `orthographic`, `sky`, `atmosphere`, `loading` and `collisions` are declared in Rust as the
  zoom range and the background were: their setters, their live options (`<IsardMap>`'s props) and their sending to a
  new engine (`GeoMapApi.sendSettings`, after a GPU loss) are generated. Their options move from `GeoMapOptions` to
  `GeoMapSettings` (which it extends: same fields); the settings' optional fields accept `undefined` (`minZoom`,
  `maxZoom`, `maxPitch`, `background` too), the setters' parameter is named after the setting (`setSky(sky)`). The
  declared settings now reach a new engine once the map adopts it (after its task host, before its camera and layers)
  rather than within its creation: the same calls, in another order (`tests/fixtures/map-engine-state.json`).
  `project`, `unproject` and `surfaceAt` are generated too. `map/engine-settings.ts` is folded into `settings.ts`.
- A Rust host's WGSL layer (`Engine::wgsl_layer_mut`) sets its attributes, indices, textures and uniforms on
  `layer.draws`, and its place by `layer.anchor`; the layer is `isard_layers::custom::CustomLayer`.
- A raster layer masked by a vector tiles' layer (`mask: { vectorTiles, layer, filter }`) is cut by the engine: the
  polygons are drawn into pages of their own over the ground's (`Ground::draw_mask`, `isard-engine`'s `vector_masks`),
  the raster drawn through them. What changes: the edge is as sharp as the ground at any zoom; the raster's own tiles
  are all fetched (none is left out for being wholly out of the mask) and it is not drawn where the vector tiles still
  load; a raster in another grid can be masked so (it threw);
  the other side of the same polygons loads nothing again; the vector tiles' credits are shown. The Canvas 2D drawing of
  tiles in the basemap workers (`render`), `VectorTiles.tileLoader` and the wasm `setRasterSource`'s loader are gone.
- A raster layer masked by another raster layer (`mask: { raster }`, with `range` and `encoding` for its altitudes) is
  cut by the engine, on the web and natively alike: drawn into the ground's composed pages through the other layer's
  tile there (wasm `setRasterDataMask`; `renderer::draping`'s `PageMask` and `MaskPages`, `compose_page.wgsl`). The page
  no longer fetches both layers' tiles a second time, decodes the altitudes and cuts each tile on a canvas (the
  TypeScript `decodeHeights` is gone: an encoding's weights are `relief::encodings::Encoding::weights`, read by the
  CPU and the GPU). What changes: the masked layer's own tiles are all fetched (none is left out for being wholly out
  of the mask); the other layer is read as the map loads it (its `minZoom`, its own mask, its tiles of the time shown),
  and where it has no tile loaded the masked layer is not drawn; a raster in another grid, a COG included, can be
  masked by a raster and mask one (it threw);
  `setMask` with another raster loads no tile again.
- A vector basemap's fills and lines no longer wait for the style's sprites: its tiles are asked at once, its labels
  given to the layer once their icons are loaded and brought by a labels task of each tile, without cutting it again
  (as MapLibre asks its tiles before the sprite is in). Only the tiles that show a pattern wait for the sprites. The
  map is not idle until the labels are there. The same natively.
- A style's `raster` layer out of its zoom range (OpenFreeMap Liberty's hillshade, zoom 0 to 7, over a city) loads no
  tile: `vectors()` adds it to the map the first time the zoom shows it.
- The vector tiles cut from one source tile are each shown as soon as they are ready: the worker runs their tasks one a
  turn of its event loop, not all of them before the first answer; and they are
  not labelled before a labels task has read the labels' glyphs, their labels then thrown away.
- `setQuality`, `getQuality` and `setTargetFrameRate` declared in Rust and generated (`map.api.ts`, Python's
  `get_quality`, `set_quality`, `set_target_frame_rate` added); the quality's levels and 'auto' stepping down are
  `isard_graphic_engine::streaming::quality`, kept by the map module's `MapModel` (`map/quality.ts` removed). The
  frame loop asks the map module once a frame whatever the quality (before: only under 'auto').
- `setProjection` declared as a setting (`projection` moved from `GeoMapOptions` to `GeoMapSettings`, same flattened
  field): one engine call `setProjection(globe, plane)` in place of `setGlobe` and `setPlane`, sent with the other
  declared settings once the map adopts a new engine.
- `pickSurface` declared in Rust and generated: a map method's result can be made by a converter (`convert`, from
  `map/readings.ts`).
- A followed WFS (`followWfs`): its defaults (the Géoplateforme, level 15, 5000 features, 64 tiles kept) and whether
  the layer's features are to be set again are the engine's follow's (`isard_layers::feature_layers::follow`); the
  engine's `addFollow` takes undefined for a default, `followShown` gives undefined while the layer has its tiles.
- Lint: a public method of `GeoMap` (`map.ts`) outside the list of `scripts/lint/map-surface.ts` fails (decision D2).
- A COLLADA model runs in one call of the COLLADA module in the decoding workers (slice 27.2d), as natively
  (`city::models::file::decode_collada`, one implementation): the module downloads its textures through the `Fetch`
  port, side by side (each at the URL the page gave for its path, else next to the document; one that fails is left
  out, its material taking its color), decodes the document and decodes its images by `createImageBitmap` in the
  worker (before: by the page, one after the other, on the main thread); a texture that does not decode is null,
  said in the console. The document itself is still downloaded by the worker while the module loads. The module's
  exports `colladaImages` and `decodeCollada` become `runColladaTask` (internal). A model layer's task is now named
  by its file's format (`glb`, `collada`, `ifc`, `ModelFormat::name`) and its input is the file's URL: the worker
  picks the module from the name, and `readModelInput` is gone.
- `openGeoPackage` reads a file with the archives module, the Rust reader of `map.addGeoPackage` and of MBTiles files:
  the second SQLite and WKB readers, in TypeScript, are gone. A table the file does not have is an error (it was an
  empty collection), and past 64 MB a file on a server that ignores range requests is an error, as for its tiles. A
  table's pages are asked for together, up to 1 MB a request, rather than one by one: 61 requests instead of 7,521 for
  a file of 30 MB. The readers' own exports are removed: `SqliteFile`,
  `geoPackageOf`, `parseWkb`, `parseGeoPackageGeometry` and the types `ReadBytes`, `SchemaEntry`, `SqlRow`, `SqlValue`
  (isard draws data, it is not a SQLite library: `openGeoPackage(url).contents()` and `.features(table)` stay).
- The vector tiles that are not among the view's first are fetched at the `'low'` fetch priority (`'auto'` before): a
  browser that treats `'high'` and `'auto'` alike for `fetch` (Chrome) handed its connections to the tiles in any
  order, and where connections are few (HTTP/1.1, other downloads under way) the tile at the screen's center could come
  after those around it.
- `map.setSpec` and `isard/react`'s `<Layer type="ground">` move a ground layer's changed `bounds` with `setBounds`
  instead of making the layer again. `GroundLayer.setBounds` no longer writes into the options object it was made with.
- `isard/react`: `EffectProps` is `EffectOptions` (its fields the same), `ViewshedProps` names `<Viewshed>`'s props.
  `HandWrittenLayerSpec` holds the trees alone; the ground and shader layers' descriptions are in `LayerSpec` itself.
- The vector layers' tiles, the trees, lamps and street furniture, the tiles of COGs and of NITF images are tasks of
  the one task worker (`decoder.worker.js`), on a second pool of that script beside the decoding tasks' (same count of
  workers as the basemap workers had, at least one), so a vector tile does not wait behind a 3D Tiles decoding. The
  source tiles a worker keeps for its tasks are kept by the vector tiles module itself (least recently used, weighed
  in bytes, the worker's share of the quality's `cachedMegabytes`): a task's source tile is no longer copied into the
  module at each task. `basemap.worker.js` is gone, and with it the options `basemapWorkerUrl` (Python's
  `basemap_worker_url`) and `VectorTilesOptions.workerUrl`, and the package's `./basemap.worker.js` export: `workerUrl`
  names the one worker. `VectorTilesOptions.workers` gives a `VectorTiles` task workers of its own. The first vector
  tile that fails is reported by the page (once), whatever the failure; a download in flight when the vector tiles
  module traps is left to end, its answer dropped, instead of being aborted. `decoder.worker.js` 19 → 25 KB gzip (the
  modules' glue moved from `basemap.worker.js`), `isard_vector_tiles_bg.wasm` 247 → 263 KB gzip.
- Past 255 layers with features' ids, the page says once in the console that the effects are drawn without these ids
  (they were already, unsaid).
- The map's loop of a frame lives in the map's crate (`isard_map::map::Map::update`, with its picking and its masks
  of data): the relief, the raster layers composed on the ground and the other layers in their order. The map finds
  its raster layers by `Layer::ground_source`, and the ground asks each raster layer once a draw for all its tiles.
  When a tile of the ground is shown as its four children for a frame (a zoom out past a level, over a vector
  style), its raster layers are still asked for it in that frame. No API change.
- The map keeps a copy of what `setClipVolume` and `setViewshed` were given, as it does for `setSwipe`: an object or
  a list the caller changes afterwards no longer changes what a new engine is given after a GPU loss.
  `getClipVolume()` returns that copy, not the caller's object.
- A uniform whose type cannot be told from its numbers is refused with the layer it was given to: "a ground layer's
  uniform of 5 numbers needs its type", "a shader layer's uniform…" (a shader layer's said "a ground uniform").
- The other layers `isard-engine` held are their domain's: `isard_engine::models` is `isard_layers::city::models::layer`,
  `imagery` is `isard_layers::imagery::layer`, `symbols` is `isard_layers::labels::placing` (the map's symbol layers given
  as a list), `flows` is `isard_layers::fields::step`, `viewshed` is `isard_analysis::visibility::viewshed::drawn`,
  `sights` is `isard_analysis::visibility::sight::drawn` and `probe` is `isard_analysis::visibility::probe`.
- The vector tiles module is downloaded and compiled once, by the page, then given to its workers, instead of once by
  each of them: the first tiles of a map come sooner on a slow network.
- MapLibre expressions in the styles the page evaluates itself (labels, volumes, roofs, military symbols) are evaluated
  in Rust (`isard_layers::feature_layers::values`), by the evaluator of the feature layers and of the vector tiles: they
  gain its operators (`slice`, `index-of`, `let`, the trigonometry…). An operator of MapLibre isard does not know, at
  the top of an expression too (`["distance", …]`), is warned about once and gives no value; a list headed by any other
  text is still a list. A label whose expression gives a number shows it, one whose expression gives nothing shows no
  text (both threw). A property that is an object, a BigInt or a number that is not finite has no value; a label's runs
  (`[{ text, scale }]`) come from a property alone (`["get", "runs"]`) or a `literal`, no longer from inside another
  expression. The properties read cross to Rust a column each: as fast as the TypeScript evaluator or up to twice
  faster from a hundred features on, 0.1 to 1.6 µs more a call for a single feature.
  What these styles give changes where the TypeScript evaluator was not MapLibre's:
  - `<`, `<=`, `>` and `>=` between two types give no value, so a filter leaves the feature out:
    `[">", ["get", "pop"], 1000]` no longer keeps `pop: "5000"`. Write `[">", ["to-number", ["get", "pop"]], 1000]`.
  - `to-number` reads an empty text, null and a missing property as 0; it went on to its next argument. For a fallback
    there, write `["match", ["to-string", ["get", "pop"]], "", 7, ["to-number", ["get", "pop"]]]`. A text that is no
    number, without a fallback, gives no value; it gave 0.
  - A missing property equals null: `["==", ["get", "pop"], null]` keeps the features without `pop`, as those where it
    is null. Add `["has", "pop"]` to keep the latter only.
  - `number`, `string` and `boolean` give no value when none of their arguments is of their type; they gave the last
    one.
  - `interpolate-hcl` and `interpolate-lab` interpolate in their color space, no longer in RGB, and `cubic-bezier`
    follows its curve, no longer a straight line. Write `interpolate` and `["linear"]` for the values of before.
  - Arithmetic counts a missing property as 0; it gave not a number. For no volume where its floor or ceiling is
    missing, as before, write `["case", ["has", "top"], ["*", ["get", "top"], 0.3048], null]`.
  - A volume whose floor or ceiling an expression reads from a property that is null is not made, as from one that is
    missing; the null was 0. Write `["coalesce", ["get", "floor"], 0]` for one on the ground.
- An immersive session's eyes are laid into the session's layer by the renderer (a pass off the frame with a
  viewport), no longer by a pass of the page's engine: the layer's texels outside the eyes' viewports are cleared
  transparent, where they were opaque black.
- A ground layer's errors are worded as a shader layer's: an unknown texture format lists the formats there are, a
  region out of a texture's bounds and too few bytes are told apart, each starts with "ground layer:". A ground
  shader that does not compile is reported by WebGPU itself, as a shader layer's.
- A ground layer's and a shader layer's uniforms are 0 until they are set, where a shader layer was not drawn before one
  was; an empty region given to update a shader layer's texture is refused, as a ground layer's was. A ground layer's
  WGSL is kept as long as the page, as a shader layer's: write what changes in its uniforms, not in new code.
- `isard-native` is one application on wgpu and on Metal: `--model`, `--nitf` and `--pixel-ratio` in the window work on
  Metal too, `--fly` and touch gestures through wgpu. A layer that cannot be opened stops the application on both.
  Escape quits on Metal too, and its window is named "isard". On both a frame is drawn only when something asks for it
  (a tile arrived, a gesture, a delay over), where Metal drew at every refresh while the map loaded.
- What a vector basemap draws of its style is worked out by the engine, the same for the page and the native
  application (`isard_layers::vector_tiles::layer`: `drawn_layers`, `labels_of_style`; `maplibre_style::load`,
  `maplibre_style::sprites`): the style layers of `vectors()`, the style of `labels()`, the flat buildings of the map's
  basemap, the sprites loaded. The page only runs the application's functions (`layers`, `streets`) and decodes the
  sprites' sheets. `loadVectorStyle` gives the engine's style (`LoadedVectorStyle`), which `Engine.addSprites` takes in
  place of `addSprite`; `new VectorTiles` no longer takes the function that loaded its style, meant for the SDK's tests.
- 3D Tiles' features shown by their dates (`Tiles3dOptions.time`) are chosen by the engine, from the properties its tiles
  hold: without a `featureColor`, no JavaScript runs for a tile any more, and only the tiles whose features come or go at
  the map's time are colored again. Their dates are read as those of the other layers (`isard_map::time::dates`), no
  longer by `Date.parse`: a text that is not a date with its year first in four digits (`March 7, 2020`, `07/03/2020`,
  `07/03/20`, `c. 1900`), a date with dots (`2020.03.07`) or a time on twelve hours (`2020-03-07 10:20 PM`) is no date, a
  time without a zone is in UTC, a year before 100 is that year.

### Added

- `isard-layers::city::splats` places a scene of Gaussian splats on the globe as a tileset of one tile (`Placement`,
  `tileset`), the same matrices as the SDK's `addSplats` (`tests/fixtures/splats-placement.json`, recorded on
  `lidar/splats.ts`); a 3D Tiles source reads a root tileset made in memory without a download
  (`Tiles3dSource::in_memory`). `addSplats` moves onto them in a next step.

- `registerCrs(name, '+proj=…')`: a proj4 definition on WGS 84's datum, in metres, read by isard itself and named for
  every place that takes a CRS; the basemap workers are sent its parameters (read on the page, by the texts module
  compiled at the first definition), so vector tiles in such a grid (`ogcVectorTiles`) work too.

- proj4 definitions read in Rust (`isard_geodesy::proj4::parse`, or `parameters` into a `CrsParameters`, no PROJ):
  Lambert conformal conic, transverse Mercator and UTM, polar stereographic, longitudes and latitudes, Web Mercator
  and `+init=epsg:N`, on WGS 84's datum
  (GRS 80, WGS 84 or a null `+towgs84`) and in metres; any other method, datum, unit or key refused by name. Checked
  against PROJ 9.8 on `tests/fixtures/proj4.json` (56 definitions, `scripts/test/proj4-fixture.ts`). A point cloud's
  proj4 CRS (Potree) is now read by it: any definition of a built-in CRS is recognised, not three patterns, and a
  UTM zone on another datum (ED50) is no longer taken for WGS 84's.

- `ModelLayer.setStoreys(i)` / `getStoreys()` and the `storeys` option: an IFC model's storeys shown from the lowest
  up to the `i`-th, those above neither drawn nor picked, with no new meshing. `ModelLayer.getIfc()`: the model's place,
  storeys and elements once its first storey has arrived; a picked element's feature (`hit.feature`, 'hoverfeature')
  carries its IFC class, name and storey, and with `pickFeature` its property sets, read then from the file the worker
  keeps open until the layer is removed. An IFC model arrives storey by storey from the lowest up, the first drawn
  while the others are meshed. `addModels`' `instances` is optional for IFC.

- The *3D Tiles in Draco* example, in its five versions: 232 small b3dm tiles of the Lille photomesh around the Grand
  Place, their geometry compressed with Draco (26.6 MB, served from isard-data `v12`), so that the visual tests and
  `bun run perf` go through the Draco module on many small tiles. `scripts/dev/draco-tileset.ts` makes the tiles from
  the Métropole Européenne de Lille's 3D Tiles (Licence Ouverte 2.0).

- `bun run bench` and the benchmark's page against CesiumJS 1.147.0 (the Lille mesh, Bâtiments 3D, the relief: the
  ortho by WMTS, the RGE ALTI by a `CustomHeightmapTerrainProvider` reading the grids iTowns reads) and Siradel's
  Horizon 26.1.1 (the relief only: its 3D Tiles are 1.0 only and it requests none of the Lille mesh's tiles);
  `--engines=cesium,horizon` runs some of a scene's engines.

- The public API declared once in Rust and generated (prototype, on the feature layers and the camera's limits): inert
  `cfg_attr(isard_api, api(...))` attributes on the engine's declarations, read into `scripts/build/api.json`, the
  contract kept in git, from which wasm-facade (0.3.0, from crates.io and npm, its extractor in the npm package)
  writes the TypeScript facade, the React components, `<isard-map>`'s attributes and the Python methods, isard's
  targets its plugins. The generated code is in whole files, not in git, written first by `bun run build` (`bun run
  api` alone): `GeoMap` extends the generated `GeoMapApi`, `GeoMapOptions` the generated `GeoMapSettings`, Python's
  `Map` the generated `MapApi`. A feature layer's class is declared in Rust with what its constructor takes first
  (`deps = "map: GeoMap"`, the type's module in `wasm-facade.toml`'s `[imports]`): `new LineLayer(map, options)`, made
  and placed by `map.addLines(options)`; a property is a pair of methods (`accessors = "methods"`, `getMaxPitch()` /
  `setMaxPitch(value)`).

- `addCrsGrid`'s `extent`: the grid kept to an area, by default Lambert-93's area of use for Lambert-93, its lines no
  longer drawn across the world on a wide view (`CrsGrid.area`, that area's box in the CRS); its `footprint`: that
  rectangle shaded and edged under the lines, bent as the map draws it. The Lambert-93 example, in its five versions,
  with Web Mercator's grid beside Lambert-93's and Lambert-93's rectangle shaded: the two grids part away from Paris,
  the rectangle bends; in the TypeScript version, on the globe too.

- The style expressions `sin`, `cos`, `tan`, `asin`, `acos` and `atan` (#461), `to-rgba` (#462), `slice` and
  `index-of` on texts (by their characters) and lists, negative positions included (#463), `let` and `var` (#464), and
  the interpolations `interpolate-hcl`, `interpolate-lab` and `cubic-bezier`,
  as MapLibre evaluates them, in the styles of `vectorTiles().vectors()` (the Rust evaluation below). The labels, the
  images of tiles and the page's own reading of a style (its TypeScript evaluation) do not have them yet.

- Blurred circles (#465): `addCircles`' `blur`, MapLibre's `circle-blur` (the share of the circle, its stroke
  included, its edge fades over: 0 sharp, the default; 1 opaque at its center only, a glow), the fill fading into the
  stroke over the same width, as MapLibre draws it; changed with `setStyle`. The circle layers of
  `vectorTiles().vectors()` take each feature's `circle-blur`, through the same shader. The MGRS example's position
  glows.

- The Géoplateforme's services beyond geocoding, open and without a key: `geoplateformeReverseGeocode(lonLat)` (the
  addresses and points of interest at a position), `geoplateformeRoute(start, end, { profile, optimization })` (a
  route on the BD TOPO by car or on foot: its line, length, time and box; undefined where no road joins the places),
  `geoplateformeIsochrone(point, value, { profile, cost, direction })` (the area reached within a time or a distance)
  and `geoplateformeElevations(lonLat)` (the ground's altitudes at points, without loading any tile, NaN where there is
  none). Catalogs: `wmtsCapabilities(url)` and `parseWmtsCapabilities(xml)` (a WMTS's layers and tile matrix sets, as
  the document says them), `ogcCollections(url)` (an OGC API's collections: their ids, titles, extents, CRSs and
  tilesets). All in Rust, in a new crate `isard-services` (`crates/domain/services`: the traits `Geocoder`,
  `ReverseGeocoder`, `Router` and `Elevation` over the `Fetch` port, an application plugging its own; the
  Géoplateforme's their default implementations). In the page, the services module (`bindings/services`,
  `isard_services_bg.wasm` beside the other assets, `assetsUrl`) writes the requests and reads their answers, the page
  downloading them with its own `fetch` and request rules; it is fetched the first time a service is asked, or before
  by a search box (at idle once its map has drawn, or as it is focused). What it reads crosses as one `Float64Array`
  and one string, rebuilt into records by the SDK's functions, generated from the binding's declarations
  (`services/services.api.ts`, wasm-facade): a geocoding no slower than main's TypeScript. Their contract: the
  Géoplateforme's and an OGC API's real answers recorded (`tests/fixtures/services.json`, `bun
  scripts/test/services-fixture.ts`), read by the TypeScript and the Rust tests alike, no network in CI.

- Picking in the native app, on wgpu and on Metal through the same picking pass
  (`isard_graphic_engine::renderer::picking`): the feature under the pointer printed when it changes, the one clicked
  on each click, with its layer and, for the buildings' vector tiles, its style layer, source layer and properties read
  from the source tile; `--pick X,Y` with `--screenshot` prints the feature at a point once the map has loaded. Which
  layers a picking pass draws, their numbering and the fills picked on the CPU are `isard_engine::map::Map`'s, shared
  by both backends.

- `isard-map` (`crates/domain/map`), the target's map crate, created with its time (slice 8a of the migration):
  `time::dates` (civil dates, CF units), `time::steps` (the step shown at a
  time, the steps around it: one version for the rasters' `{time}`, the winds' fields and the clock's steps),
  `time::clock` (the map's clock, pure: the frames' time given by whoever draws, no `requestAnimationFrame`),
  `time::sun` (the sun's position, the night under it). Reached by the SDK through the map module
  (`bindings/map`, `isard_map_bg.wasm`, embedded and compiled with the first map, 26.5 KB gzipped), its functions
  generated (`map/time.api.ts`). Checked against external references: the CF dates against ecCodes and cftime
  (`tests/fixtures/cf-dates.json`), the sun against NREL's SPA within 0.05° (`sun.json`), the clock against what the
  TypeScript one did (`clock.json`); the feature dates' contract against `Date.parse` (`dates.json`) tests the
  TypeScript reading that stays; `scripts/test/time-fixture.ts` writes the first three.

### Changed

- The SDK's CRSs are generated from `bindings/geodesy` (`geodesy/geodesy.api.ts`): `Crs` is now a class (`forward`,
  `inverse`, `forwardMany`, `inverseMany`, `gridNorth`, `isGeographic`), the names' registry is the geodesy module's
  (`isard_geodesy::crs::Registry`) and an application's own object (proj4js's converter) is an `ApplicationCrs`
  (`CrsLike = string | Crs | ApplicationCrs`). `lambertConformalConic`, `transverseMercator` and
  `polarStereographic` take the ellipsoid as `a` and `f` (GRS80's, WGS 84's for the polar one, by default) instead of
  `ellipsoid: [a, f]`. A name already looked up is found again without a call to the module (`getCrs` by name some
  13 times faster, `gridNorth` by name 4 times); an application's CRS's grid north is computed in Rust
  (`isard_geodesy::crs::grid_north_of`). The hand-written `geodesy/crs.ts` is gone (GeoJSON's reprojection in
  `data/reproject.ts`, `crsOfWkt` in `geodesy/wkt.ts`). The geodesy module grows from 30 to 45 KB gzipped (the
  registry of names, the class `Crs`), its compilation at the first CRS 0.13 → 0.16 ms; the texts module, which now
  reads the proj4 definitions, from 48 to 56 KB.

- Points of three numbers or more (`stride`, a height after the longitude and latitude) reprojected by a built-in CRS
  in one call to the geodesy module, as pairs were, instead of a JavaScript call per point: 1.7 to 1.8 times faster
  (Lambert-93 61 → 35 ns a point, UTM 131 → 82, `forwardMany` on 1 M points, Bun). `isard_geodesy::crs::Registry`,
  the registry of CRS names in Rust, checked against what the SDK's registry does (`tests/fixtures/crs-names.json`).

- IFC models are read by the models layer: `map.addModels({ url, format: 'ifc' })` (and `webIfc` for web-ifc's
  folder). web-ifc meshes the geometry in the decoding workers (or the page without them), and the IFC module,
  `isard_ifc_bg.wasm` (`bindings/ifc`, loaded with the first IFC model), reads the rest in Rust
  (`isard_layers::city::ifc`: the ISO 10303-21 file's storeys, elements, properties and property sets, placement from
  its `IfcMapConversion` or its site, the parts meshed by storey and color), tested against the files the previous
  reader read. One layer a file, no longer one a storey: `loadIfc`, `IfcModel`, `IfcOptions`, `IfcProperties` (`isard`,
  `isard/formats`), `storeyModel`, `placeIfc` and the React `<Ifc>` (`IfcProps`) are removed; `IfcElement`, `IfcPlace` and
  `IfcStorey` stay, now what `getIfc()` returns (an element's `type` is `class`). Without `instances` the model stands where its file places it;
  the properties are read with the file and given by the pick, not asked of a worker keeping the file open. An IFC
  file is read on the web only: the native `addModels` and the native app refuse it (web-ifc is a JavaScript library).

- COLLADA models are read by the models layer: `map.addModels({ url, format: 'collada' })` (the textures fetched next
  to the document), decoded in Rust (`isard_graphic_engine::formats::collada`, quick-xml) by a module of its own,
  `isard_collada_bg.wasm` (`bindings/collada`), which the decoding workers (or the page without them) load with the
  first COLLADA model, as the Draco and KTX2 modules are, and natively on a thread, into the same mesh as a glTF file, with no glTF binary made in
  between. `loadCollada`, `parseCollada`, `colladaImages` (`isard/formats`) and the React source `collada(url)` are
  removed: give the URL and the format to the layer. A COLLADA document given as `data` takes its textures in
  `images` (their bytes by their paths in the document), as `parseCollada(text, images)` did. The native app's
  `--model` reads a `.dae` as COLLADA.

- A model layer's file is loaded through the map's model tasks (the `Tasks` port of `isard-system`,
  `isard_layers::city::models::file`), one task per layer, cancelled when the layer is removed: natively on threads the
  application gives (`Engine::set_model_tasks`), which download it through the `Fetch` port and decode it there
  (Draco and the animations included, its images then by the application's decoder), no longer on the window's
  thread; in a browser on the page's decoding workers as before (`setModelTasks`, `modelArrived`, `modelFailed`), or, with
  `workers: false`, in the page by the same decoding job (`decoding/decoder.ts`, which the worker now only wraps).

- The native application draws model layers (`--model URL|PATH`, again for more; through wgpu): a glTF binary standing
  at the view's center on the relief, its file loaded by the same model tasks as the SDK's, on threads; isard's native
  network reads a `file://` URL from the disk.

- The drawing order of a map's layers is `isard-map`'s (`isard_map::map::layers::Layers`), one implementation for the
  page and the native application: the application's labels over all, a basemap's labels kept on top of the layers
  added after them, the others under them, moved under another layer or to the bottom. The page keeps it across its
  engines in the map module (`MapModel`): a layer added before the engine, or made again after a GPU loss, keeps its
  place and its rank, nothing replayed; the engine gets the order with `setLayerOrder` (the engine's `moveLayer(id,
  index)` is gone). The native application keeps its basemap's labels on top too. The legacy engine's map holds
  `isard_map::map::layers::Layers` (`isard_engine::map::Layers` an alias of it, `LayerSlots` what it reads besides
  the order). Checked against `crates/domain/map/data/layer-order.json`, recorded on `LayerStack` before it went;
  `packages/typescript/src/map/layer-stack.ts` deleted. Two behaviours change, as MapLibre keeps a style layer's
  place whatever its source does: a layer whose creation failed keeps its place in the order, and a `moveLayer` whose
  `before` failed puts the layer on top. What the map asks of a layer (`forget`, `drape`, `pickable`) is
  `isard_map::map::layers::Layer`, the engine's `LayerState` built over it.

- The map's time and sun are `isard-map`'s, held by the page's map object of the map module (`MapModel`: layers,
  clock, sun, kept across the engines, nothing replayed after a GPU loss); `setTime`, `getTime`, `play`, `pause`,
  `isPlaying`, `getClock`, `setClock` and `setSun`, the `'time'` event, `ClockOptions` and `SunOptions` are declared
  in Rust (`crates/domain/map/src/map/api.rs`) and generated, with their options taken again by the bindings
  (`time`, `sun`); the sun's light (its position, the shadows fading with the night, none at a low quality) is
  computed there (`isard_map::time::sun::Sun::light`). wasm-facade's map methods may call the map module's object
  (`map = "<jsName>"`, `option = "<name>"`) instead of the engine. The camera's limits and the background are declared
  in `isard-map` (`legacy/crates/engine/src/public/settings.rs` deleted). Python's generated methods convert dates.

- A map description's keys are declared in Rust (`isard_map::map::api::DescriptionKey`, `api(description)`), its
  `MapDescription` type generated and its JSON Schema made from it (`scripts/build/api/schema.ts`, the schema
  unchanged); `packages/typescript/src/map/description.ts` and `scripts/docs/schema.ts` deleted. What changes from one
  description to the next (`map.setSpec`) stays in the SDK's TypeScript until the layers' and the scene's options are
  held in Rust: ported to `isard-map` and read from the page's objects through js-sys (~30 crossings a layer), it made
  `setSpec` three times slower (reordering 100 described layers 0.2 ms → 0.6 ms).

- A model layer's instances, their paths and which of them a view shows are `isard-layers`' (`city::models`), its
  model on the GPU and its draws the graphic engine's (`renderer::models`), held together by the legacy engine
  (`isard_engine::models`) with the drape until its slice; `legacy/crates/core/src/city/` and the scene's
  `city/models.rs` are gone. The instances in view are culled with the camera's `View::frustum`. Checked against
  `tests/fixtures/model-instances.json`, recorded on the former code, read by the TypeScript and Rust tests.

- A model layer's animation is stepped by the engine (`isard_layers::city::models::ModelLayer::advance`, from the
  frame's time, or the map's for `clock: true`) rather than by a loop of the page's animation frames; the layer asks
  for another frame while its clip plays. A clip carries on from where it was when the same animation object is given
  again (a new object starts it over), and after a GPU loss.

- `ModelLayer` and `map.addModels` are declared in Rust (`isard_layers::city::models::api`) and generated
  (`city/models.api.ts`; the numbers the engine takes in `city/model-numbers.ts`); `city/models.ts` is gone. The
  setters take one value each and have their getters: `setGlow({ from, color })`, `setHighlight({ feature, color })`
  (was `setGlow(from, color)`, `setHighlight(feature, color)`), `getInstances`, `getGlow`, `getHighlight`, `getDrape`,
  `getAnimation`; `position(index)` is `getInstancePosition(index)`; `setInstances` no longer takes the altitudes'
  reference (the layer's, given at its creation) and takes packed numbers too (seven an instance); `glow` and
  `highlight` are options of `addModels`. The public types are looser: `instances` may be numbers packed in a
  `Float64Array`, and `ModelPath.points` arrays of numbers. A model's bytes become a `blob:` URL once, on the page,
  revoked once the layer is removed; the engine takes a URL (`addModels(url, altitudeReference)`). The map's time goes
  to the engine in one call for every model layer (`setMapTime`, which replaces each layer's `setModelTime`), so a map
  of model layers without paths makes one call a change of the time. A clip on the frames' time plays on where it was
  in a new engine (after a GPU loss).

- A decoded mesh's uploads are the graphic engine's (`isard_graphic_engine::renderer::meshes` and `images`), one
  implementation for the models and the 3D Tiles, natively and on the web: `UploadedMesh` (a model's primitives in
  f32 with their skins and morph targets, a 3D tile's quantized in its box, 16-bit indices where they fit, its points)
  and its images (decoded ones compressed in BC1 or ETC1 or RGBA8 mipmapped, KTX2 transcoded); the levels a worker
  transcoded go through the GPU memory port's `compressed` like the native ones, no longer through wgpu's own copy.
  The vertices' layouts (`meshes::vertices`: `Quantization`, interleaved, skin, morph offsets) moved from the 3D
  Tiles crate, which calls them. Checked against `tests/fixtures/mesh-uploads.json` (buffers, checksums, image
  formats and mip levels, recorded on the uploads before they moved). `isard_scene::city::{meshes, images}` deleted.

- The Draco and KTX2 decoders are modules of their own on `isard-graphic-engine`, no longer versions of the 3D Tiles
  module: `isard_draco_bg.wasm` (`bindings/draco`, 104 KB gzipped instead of 190) decodes a tile's Draco geometry
  alone, the 3D Tiles module listing its requests and reading the tile with it, as CesiumJS and three.js do;
  `isard_ktx2_bg.wasm` (`bindings/ktx2`, 315 KB instead of 412) replaces `isard_basis_bg.wasm`: a page that serves the
  package's files itself serves `isard_ktx2_bg.wasm` in its place. `isard-tiles3d`'s features `draco` and `basis` are
  gone (its `native` feature turns on the graphic engine's `draco`).

- The glTF, meshopt, Draco, KTX2 and texture compression readers and the bytes reading moved from `isard-tiles3d` to
  `isard-graphic-engine::formats` (the glTF's accessors, splats and animation under `formats::gltf`), a model's pose to
  `isard_graphic_engine::scene::rig`; the features `animation`, `draco` and `ktx2` are the graphic engine's, those of
  `isard-tiles3d` forward to them. A transcoded KTX2 image's format is an `isard_rhi::BlockFormat`. The glTF decoder is
  checked against glTF Transform (`bun scripts/test/gltf-fixture.ts`, `crates/technique/graphic-engine/data/gltf.json`).

- A vector tile's picked feature is read by the engine from its source tile's MVT bytes, as MapLibre reads it: the
  workers hand the source tile over once per source tile (`setVectorTileFeatures(id, key, [z, x, y], bytes, …)`, its
  bytes only while the engine does not keep them, `hasVectorTileSource(id, z, x, y)`; shared by the tiles cut from it
  past the source's deepest level), the picked feature alone read from them, and no longer copy a properties object
  per styled feature to the page. `pollPick`'s hit
  names the tile (`node`) and the feature's index there; `vectorTilesDrawn` no longer numbers the features. The
  request queue, the block of pixels and the numbering kept per request are written once, in
  `isard-graphic-engine::renderer::picking` (moved from `isard-core::pick`).

- A frame's work in one order on the page and in the native app, run by the renderer's frame function
  (`isard-graphic-engine::renderer::frame`): the results of the tasks that finished, the changes, the draw, then the
  GPU's objects given back let go after the draw rather than before it.

- The vector tiles' selection a step of the renderer's frame function on the page and in the native app, between the
  changes and the draw; the time a request is due returned by the frame to its host, which asks for a frame then.

- The labels placed the same way on the page and in the native app (`isard_engine::symbols::Placement`): while the
  camera moves, natively too, a placement worked out over several frames, 2 ms of each
  (`isard_graphic_engine::renderer::frame::PLACE_STEP_MS`), the labels shown following the camera meanwhile, rather
  than placed in full every frame.

- One upload budget for the whole frame, 4 ms shared by the rasters, the relief, 3D Tiles and point clouds
  (`isard_graphic_engine::renderer::frame::UPLOAD_MS`), where each of these layers took 8 ms (3 with the smooth
  loading profile, which stays the frame's total).

- The passes into targets of the GPU's memory (a layer's targets off the frame, the sun's map, the camera's depth)
  begun the same way on wgpu and Metal, through `isard-rhi`'s `Commands`; on Metal the sun's map no longer keeps its
  color, which nothing reads, as on wgpu.

- One renderer walk for every backend: the draw lists are encoded on wgpu through `isard-rhi`'s `encode`, as on
  Metal; a pipeline's groups and their layouts are made from what its WGSL declares instead of being written by hand
  for each layer. What a module declares is read when the code is written, into
  `crates/technique/graphic-engine/src/shaders/reflected.rs` (`ISARD_UPDATE=1 cargo test -p isard-graphic-engine
  --test shaders` writes it, the same test checks it), a custom material's from its description: no shader parser in
  the web's engine, `isard_webgpu_bg.wasm` 851 KB gzipped (873 before). The relief's depth and its picking are drawn
  from the ground's draw list. Frames as fast as before (`bun run perf:main`).

- The GPU interface in its own crate, `isard-rhi` (`crates/systems/rhi`): the GPU's memory port (`memory::Gpu`, its
  handles, `Slots`, `Group`) and a pipeline's description (`pipeline`: vertices, steps, depth, stencil, blending),
  with the backends as features, `wgpu` (its device and frame target, the memory port, a description as wgpu's states)
  and `metal` (the WGSL translated by naga, the device, the memory port, a description as Metal's states). The
  renderer's draw lists, materials, frame graph, compute kernels, custom materials and view uniforms are
  `isard-graphic-engine::renderer`'s, every WGSL module `isard-graphic-engine::shaders`', validated as WebGPU takes it
  and translated to Metal by one test. `isard-core`'s `draw` keeps what comes from its camera and tiles; `isard-metal`
  keeps the walk of a frame's graph on Metal. Nothing drawn changes: wgpu's and Metal's pictures of the native scenes
  are the same, and `isard draws` prints the same lists (two module names in its headers).

- The former base's crates moved to `legacy/crates/` (`core`, `engine`, `scene`, `renderers/*`, `tiles3d`, `lidar`,
  `weather`, `tools`), frozen (fixes only), while the target architecture is built in `crates/`, where `geodesy`
  stays. `bun run lint` fails when a crate of `crates/` depends on one of `legacy/` (`scripts/lint/dependency-rule.ts`);
  the package, the native app and the crates' names are unchanged.

- Since the WebGL2 fallback is gone (below), isard runs only in a browser or a WebView that gives WebGPU.
  `isard-react-native` needs iOS and iPadOS 26 or later (iOS 15 before), and on Android 12 or later an Android System
  WebView 121 or later on a Qualcomm (Adreno) or ARM (Mali) GPU; elsewhere the map is not made and `onError` gets
  `isard: WebGPU is not available…`. The QGIS plugin's panel asks Qt WebEngine for WebGPU (`--enable-unsafe-webgpu` in
  `QTWEBENGINE_CHROMIUM_FLAGS`); where the panel's page still has none (Qt 5's WebEngine, QGIS 3 on most platforms, has
  none), it gives up its web view and opens the viewer in the web browser, as without Qt WebEngine; the viewer tells its
  host when its map is not made (an `error` message before any `ready`). QGIS 3.28 is still the minimum.

- `gpulost` is emitted once the new engine is adopted, its warning in the console with it, and carries `restored`: false
  when the browser gives no new device, the map then blank for good, the error reported with the browser's as its
  `cause` (`isard: no new WebGPU device after the GPU was lost, the map left blank`). `GeoMap.create`'s `WebGPU is not
  available` error keeps the browser's rejection of `requestAdapter` as its `cause`. `GeoMap.xrSupported(mode)` is false
  where the browser does not bind WebXR to WebGPU (`XRGPUBinding`), as `enterXR` would refuse the session.

- The target's crates gathered by level, one folder each: `crates/domain/` (what to show: `geodesy`, moved there from
  `crates/geodesy`), `crates/technique/` (how to draw or compute, without knowing what a map is) and `crates/systems/`
  (what touches the outside). `bun run lint` fails on a crate of `crates/` outside these folders or depending on a
  level above its own (`scripts/lint/dependency-rule.ts`).

- `isard_geodesy::wkt` renamed `isard_geodesy::file_crs`, after what it reads: the CRS a file says it is in (its WKT,
  a proj4 definition or an EPSG name) and whether its altitudes are above the geoid. Its functions and `FileCrs` are
  unchanged.

- `isard-geodesy` is a pure library: no `module` feature, no `wasm-bindgen`, an `rlib` only. The geodesy module
  (`isard_geodesy_bg.wasm`, the SDK's built-in CRSs) is built by a crate of its own, `isard-bindings-geodesy` in
  `bindings/geodesy`, the first of the target's WebAssembly entry points (`bindings/README.md`: one crate per module,
  the JavaScript boundary only). The file, its exports and the SDK are unchanged; `isard-geodesy`'s feature
  `libm-sincos`, which the module turns on, keeps its sine and cosine computed together on WebAssembly. `bun run lint`
  checks `bindings/` as it checks `apps/`, and its crates never depend on `legacy/`.

- Vector tiles are read by one MVT reader, in Rust, the first step of the target's vector tiles slice:
  `isard-layers::vector_tiles::mvt` (a new crate, `crates/domain/layers`), into columns, on the protobuf reader of
  `isard-graphic-engine::formats` (a new crate, `crates/technique/graphic-engine`). The basemap workers read their
  tiles with it through the vector tiles module, and so do the native application and the LiDAR HD index; the
  TypeScript reader and the former base's (`data/mvt.rs`, `data/pbf.rs`) are gone. The module, renamed from the
  tessellation module, is `isard_vector_tiles_bg.wasm` (`isard_tess_bg.wasm` before), its option `vectorTilesWasmUrl`
  (`tessWasmUrl` before), and it is loaded when a `vectorTiles()` layer starts, not only with `vectors()`. A polygon's
  ring is closed (its first point again at its end) and a feature without a geometry type stays one, natively as in
  the browser, as `@mapbox/vector-tile` reads them, checked on recorded tiles by `tests/fixtures/mvt.json` (made by
  `bun scripts/test/mvt-fixture.ts`). A malformed tile (a field cut short, a property past its layer's keys) is an
  error, asked for again later, the first one reported in the console; the TypeScript reader drew what it could read
  of it. A trap of the module makes its instance again with a fresh memory, where the worker used to stop
  tessellating. The module is 5.4 KB larger gzipped.

- The styles of `vectorTiles().vectors()` are evaluated in Rust, the second step of the target's vector tiles slice:
  `isard-layers::maplibre_style` (a style's layers, their expressions, legacy functions and filters compiled once per
  style) and `isard-layers::vector_tiles::styles` (a tile's features styled style layer after style layer, their
  landmarks in `isard-layers::city`), into the style of each feature's primitive (fill, line, circle, extrusion) of
  `isard-data::style` (a new crate, `crates/technique/data`), packed into the texels the vector tiles' shaders read by
  `isard-graphic-engine::renderer`. The basemap workers style a tile in one call of the vector tiles module, from the
  tile's bytes (kept in their cache and counted in it), and the native application styles its buildings by Liberty's
  own `fill-extrusion` layers, read from the style, where it had a style of its own. The engine takes a vector tile's
  styles by `setVectorTileStyles` (`setFeatureStyle` no longer for them), their patterns' places in the icon atlas
  apart; the TypeScript evaluation of the `vectors` job and the 32 floats it wrote are gone (`style/floats.ts` keeps
  the feature layers' floats). The evaluation is checked against MapLibre's by `tests/fixtures/maplibre-style.json`
  (`@maplibre/maplibre-gl-style-spec` 26.8.0: expressions and filters at their edges, and the values and filters of
  Liberty, Positron and PLAN IGN on recorded tiles; made by `bun scripts/test/maplibre-style-fixture.ts`), with no
  difference, and against the former one by `tests/fixtures/vector-tile-styles.json`. What differs from before: a
  color interpolated between two stops is no longer rounded to 1/255; `to-number` of an empty text is 0, as in
  MapLibre, and of `null` 0; a missing property equals `null` in an expression (`["==", ["get", "name"], null]`);
  `<`, `<=`, `>`, `>=` of values of two types (a missing property, a number's text) are false, not compared as
  numbers; `interpolate-hcl` and `interpolate-lab` mix in their color space and `cubic-bezier` follows its curve (both
  were linear in RGB); a legacy function without its `type` steps between its stops where its property does not
  interpolate (a pattern's image) and never matches texts as categories, as MapLibre converts it; a legacy `identity`
  function gives its property. A tile of a source in another grid (`ogcSource` in another tile matrix set) is written
  as a tile of its own for the module (`data/mvt-writer.ts`). The vector tiles module is 90 KB larger gzipped (146.5
  KB), the engine 2.5 KB.

- A tile of `vectorTiles().vectors()` is prepared in one call of the vector tiles module, the third step of the
  target's vector tiles slice: read, styled, cut to the tile and made ready for the GPU
  (`isard-layers::vector_tiles::prepare`), its arrays copied out of the module into one buffer handed over to the page.
  The cut is in Rust (`isard-layers::vector_tiles::cut`: polygons ring by ring with their roofs, lines simplified,
  circles, backgrounds, past the source's deepest level from its tile there), on the clip of rings and lines and the
  simplification of lines of `isard-graphic-engine::scene`, with the triangulation and the lines' pieces that moved
  there from the former base; the buildings' extrusion and roofs moved to `isard-layers::city`, the tile's mesh to
  `isard-layers::vector_tiles::mesh`. The native application prepares its buildings by the same call, as the browser does: their roofs from their data (`roof:shape`, `roof:height`; it drew them all flat) and every styled feature of a tile kept, those with no polygon in it too (it dropped them). The module is
  built from `bindings/vector-tiles` (`isard-bindings-vector-tiles`), no longer from the former base's `isard-core`
  (its `module` feature is gone). The geometry given to the engine is the former cut's, bit for bit, checked on
  recorded tiles by `tests/fixtures/vector-tile-geometry.json`, but for the generated roofs, built with the metres of
  `isard-geodesy`'s equator (a relative 1e-11 from before, a few roofs on the other side of a threshold). A network's
  levels are simplified by the same function, by their distance to the line as before. The vector tiles module is 14.9 KB larger gzipped (161.4 KB), the basemap worker 1.8 KB
  lighter.

- UTM and MGRS, the CRS of a `.prj` and the coordinate grids computed once, in Rust: `toMgrs`, `fromMgrs`, `toUtm`,
  `fromUtm`, `utmZone`, `latitudeBand` and `squareId` are `isard-geodesy::mgrs` through the geodesy module, their
  TypeScript functions generated by `bun run api` from the binding's declarations (`geodesy/geodesy.api.ts`);
  `crsOfWkt` reads its WKT with `isard-geodesy::file_crs::read_prj`, the one WKT reader the engine's point clouds
  already used (`file_crs::read`, now on the same tree); `addMgrsGrid` and `addCrsGrid` draw the lines and labels of
  `isard-layers::coordinate_grids`, a view's in one call, in a module of their own fetched with the first grid
  (`isard_coordinate_grids_bg.wasm`): their lines drawn once it is there (`MgrsGrid.ready`, `CrsGrid.ready`). Far out,
  the MGRS grid draws the zones and bands of the whole Earth, made once, instead of those in view at every move.
  MGRS and the `.prj` reading are a second embedded module (`isard_geodesy_texts`), compiled at their first call, so
  that a CRS's first conversion compiles the projections alone, as before; it is compiled at idle once a CRS is
  used, and both while a Shapefile or a GeoPackage downloads, so that its `.prj` is read without waiting. A direct
  `crsOfWkt` call on a page that has loaded no file and used no CRS yet compiles both, once: about 0.5 ms more than
  before with `Uint8Array.fromBase64`, 1.2 ms more where base64 is decoded by `atob` (accepted). `crsOfWkt` reads a
  `.prj` longitude first unless `{ axisOrder: true }`: a GeoPackage's coordinates are x then y, but shapefiles keep the
  order their `.prj`'s axes give (the IGN's ADMIN EXPRESS communes in EPSG:4326 are written latitude first).
  Checked against PROJ, proj4js's `mgrs` and what the SDK drew before (`tests/fixtures/mgrs.json`, `wkt.json`,
  `coordinate-grids.json`, made by `scripts/test/*-fixture.ts`, read by the Rust and the TypeScript tests). The
  TypeScript `geodesy/mgrs.ts`, `geodesy/prj.ts`, `cartography/mgrs-grid.ts` and `cartography/crs-grid.ts` removed.

- The vector tiles are downloaded in Rust, through the `Fetch` port of the new `isard-system` crate
  (`crates/systems/system`, the target's systems level: the ports `Fetch` and `Clock`, the browser's implementation
  behind its `web` feature, the native one behind `native`). `isard-layers::vector_tiles::download` gives a tile's
  bytes with today's rules (given up after 10 s without an answer or 120 s for the body, an error status asked again
  after 400 then 800 ms), and runs in the basemap workers' vector tiles module (`downloadVectorTile`, with the page's
  request headers and allowed origins) as in the native application's buildings and labels. A 410 is now no tile there, as for the engine's tiles (it was an error, asked again twice). A
  download is aborted with the job that asked for it when no other job waits on the same tile, and with every download
  of the module when it traps (the module started again, the tile asked again later). The worker's TypeScript download
  of the vector tiles (its timeouts and retries) is gone; the images of a style's raster sources keep theirs, until
  the `ImageDecode` port hands the browser's response to `createImageBitmap`; the worker's cache of decoded tiles stays, shared by the labels, trees and images of tiles. Natively, the buildings' and
  labels' tiles wait 10 s for an answer (each step: name, connection, request, answer) and 120 s for the whole body, as
  in the browser, where every request waited 30 s for everything; the application's requests say `isard-native/`
  and its version. The native application's HTTP client and disk cache moved to `isard_system::native::Network`, and
  the page's request rules of the engine's module to `isard_system::web::rules`. A tile's body is handed to
  the worker as the browser gives it, never copied into the module's memory on the way. The vector tiles module is
  10.4 KB larger gzipped (171.8 KB).

- `geoplateformeGeocode` runs in the services module (`isard-services`), its places the same as before (checked on the
  recorded answers). `parseWmtsGrid(xml, layer, matrixSet)` returns a promise:
  the WMTS capabilities are read once, by the services module, for `wmtsGrid` and `parseWmtsGrid` alike;
  `wmtsGridOf(capabilities, layer, matrixSet)` makes the grid of capabilities already read (`wmtsCapabilities`).

- The tiles of `vectorTiles().vectors()` are chosen by the engine at each frame where the view or the tree changed,
  no longer every 250 ms by the page: a `SpatialTree` of the source's tiles (`isard-graphic-engine::spatial`, columns
  ready for the GPU) traversed by error on screen (`isard-graphic-engine::streaming`, generic over its source and its
  view, the 3D Tiles and point clouds to come), the same tiles in the same order as the former selection on the
  recorded views (`tests/fixtures/vector-tiles-in-view.json`). The engine asks the page's workers (natively the
  application's threads) for each tile once the moving view has wanted it 200 ms (at once at a still view), cancels a
  request unwanted for 250 ms, asks a tile that failed again after 1 s doubled up to 30 s, per tile, draws a loaded
  ancestor or the finer tiles drawn before while a tile loads, and keeps 256 MB of tiles out of view on the GPU, the
  least recently drawn let go first, in place of the 256 tiles of the page. A tile shown again from the GPU is no
  longer cut again at the next update. The engine's `removeVectorTile`, `restoreVectorTile` are replaced by
  `setVectorTileLoading`, `setVectorTileLoader`, `vectorTileFailed`, `forgetVectorTiles` and `vectorTilesDrawn`;
  `setVectorTileMesh` says whether it took the tile.

- `bun run perf:main` holds one core busy (`yes`) during every run of both sides, to keep the CPU clock of Apple Silicon
  constant: an idle machine clocked down and read more main-thread ms/frame for a branch that removed background work.

- A vector basemap's style is loaded in Rust, in one engine call, as the native application loads it
  (`isard_layers::maplibre_style::load`): the style and its source's TileJSON fetched through the `Fetch` port, its
  first vector source resolved, its raster sources and its layers kept as before; only the archived sources (PMTiles,
  MBTiles) are still read by the page. The native application reads its source's tiles and deepest level from the
  style instead of a TileJSON URL of its own. Checked against the former loader on the recorded styles
  (`crates/domain/layers/data/vector-style-sources.json`).

- `vectors()`'s style layers are read by the engine, from the style itself, into rules whose values of the zoom
  (opacity, `line-cap`, `line-join`, `line-miter-limit`, `*-translate`, `line-dasharray`) are curves evaluated at each
  frame's zoom (`isard_data::style::layer::LayerRule`, read by `isard_layers::maplibre_style::rule`): they follow the
  camera smoothly, no longer sent again by the page every tenth of a zoom level, and a zoom-dependent opacity is
  linear between all of its stops instead of four. One engine call, `setVectorStyleLayers(id, layersJson, lit)`, and
  `setVectorLayerShown(id, shown, draped)` replace `setVectorSublayers`' eleven arrays. Which lines glow at night is
  said by the engine (`isard_layers::vector_tiles::rules::is_street`) unless `streets` is given; `isStreet` asks it
  (a map must have loaded the engine). `VectorSublayer` and `dashes` are gone; `VectorGeometry`'s `paint` function takes a `StyleLayer`. Checked against the
  former TypeScript reading on Positron, Liberty, PLAN IGN grey and a closed network
  (`crates/domain/layers/data/vector-layer-rules.json`).

- A vector tile comes to the engine in one call (`vectorTileArrived`): the basemap worker packs what it prepared into
  one buffer (`isard_layers::vector_tiles::packed`), the page hands it over as it is, and the engine uploads the
  tiles waiting within the frame's upload budget (`renderer::frame::UPLOAD_MS`), a tile whose source bytes were let go
  asked for again there; the native application's threads hand theirs over the same way. Deleted: the page's upload
  queue and its `UPLOAD_MS`, `setVectorTileMesh` and its nineteen arguments, `setVectorTileFeatures`,
  `setVectorTilePoints`, the worker's per-array views (`preparedVectorTileArrays`).

- The engine starts the tasks of a vector tile layer itself, through a `Tasks` port (`isard_system::ports::tasks`:
  `broadcast`, `start`, `cancel`, `forget`, `finished`), after each frame's draw: on the page the basemap workers run
  them (`setVectorTileTasks(id, host)`, the page's side only running each task on the worker of its source tile and
  handing its result back), natively threads (`isard_system::native::threads::Threads`). The layer's style is
  broadcast once to every worker (`setVectorTileStyle(id, layersJson, tiles, maxzoom, roofs)`, a version bumped by each
  change, as MapLibre sends its workers the style's layers), each task naming its tile and that version in 14 bytes
  (`isard_layers::vector_tiles::task::VectorTileTask`); the workers and the native threads run the same function
  (`task::run`, `task::restyle`), the source tile's bytes travelling in the packed tile when the engine keeps none of
  them. Deleted: `setVectorTileLoader` and the page's loader, `hasVectorTileSource`, the worker's `init` for
  `vectors()`, the vector tiles module's `VectorStyle`, `prepareVectorTile`, `styleVectorTile` and `RoofMode` (now
  `VectorTileTaskStyle`, `runVectorTileTask`, `styleVectorTileTask`), the native application's own threads.

- A vector layer's restyle is held by the engine (`isard_layers::vector_tiles::layer`): `setPaintProperty` and
  `setLayoutProperty` go to the engine, which says what each change asks (the rules alone, its tiles' styles alone, a
  new cut), broadcasts the style's next version and restyles its tiles by tasks of their styles alone, a tile in
  flight under the former style restyled once there; the page no longer keeps its tiles nor their tasks' input. Their
  value is typed `Json` (was `unknown`; `null` takes a property back to its default). Engine exports
  `setVectorStyleLayers`, `setVectorTileStyle`, `setVectorTileStyles`, `forgetVectorTiles` and the vector tiles
  module's `styleVectorTileTask` removed for `setVectorTileLayer`, `setVectorPaintProperty`,
  `setVectorLayoutProperty`, `vectorTileKeys`.

- `VectorLayer` (`vectorTiles().vectors()`) is declared in Rust (`isard_layers::vector_tiles::api`) and generated
  (`cartography/vectors.api.ts`) over a hand-written base, as the feature layers: its options (`VectorsOptions`), its
  settings with their getters (`setFacades`/`getFacades`, `setDrape`/`getDrape`), the style properties by style layer
  with their getters, as MapLibre's (`getPaintProperty`, `getLayoutProperty`: as set, else as the style has it); its
  draped raster, 3D buildings and the page's side of its tasks behind a companions class written by hand
  (`VectorLayerCompanionsApi`, declared in Rust). Migration: `layer.layers` → `layer.getStyle().layers`,
  `layer.tileKeys` → `layer.getTileKeys()`; `VectorSublayer` and `map.addVectorLayer` are gone.

- The known vector styles and their credits (`OPENFREEMAP_STYLES`, `PLAN_STYLES`, `VECTOR_BASEMAPS`,
  `OPENFREEMAP_ATTRIBUTION`, `IGN_ATTRIBUTION`, `styleAttribution`) are written once, in a data file
  (`crates/domain/layers/data/vector-styles.json`) read by Rust (`isard_layers::vector_tiles::known_styles`, the native
  application's basemap) and generated as the SDK's constants (`cartography/vectortiles/styles.api.ts`); their names
  and values are unchanged.

- The native application draws its buildings through the page's vector layer: a basemap known by name and the style
  layers its options keep (`VectorsOptions`, as `vectors({ layers, roofs })`), read into the layer by
  `isard_layers::vector_tiles::layer::VectorTileLayer::of_style` (its first level from the style layers' `minzoom`,
  its deepest level `vector_tiles::source::OVERZOOM_LEVEL`), its threads running the steps the page's workers run
  (`vector_tiles::task::download_and_run`). The engine export `setVectorTileLoading(id, firstLevel, maxzoom, reach)`
  takes the source's deepest level and cuts past it down to the overzoom level itself (was the deepest level drawn).
  Deleted: `apps/native/src/app/buildings.rs`, the page's and the application's copies of the overzoom level, the
  application's source first level and style layers' filter.

- The map's time in Rust: `GeoMap`'s clock (`setTime`, `play`, `setClock`) is `isard-map`'s, the page keeping only
  the frames' glue (`map/clock.ts`); `sunPosition(time: Date | number, lonLat)` (now also taking milliseconds, returning the newly
  exported `SunPosition` type) and the twilight of `setSun` are computed by `isard_map::time::sun` in the `isard_map`
  module, compiled at first use; a raster's `{time}` and a flow layer's fields pick their step
  with `time::steps`; the weather crate and `isard inspect` read the CF times through `isard_map::time::dates`
  (`legacy/crates/weather/src/time.rs`, `util/sun.ts` and the clock's logic deleted). A `play` from outside its
  range tells its watchers once, not twice. The native app's sun is the SDK's at a summer evening's date over its
  first view (21 June 2026, 17:30 UTC) instead of fixed angles. Stated exception: `util/feature-time.ts` (a
  feature's dates, its masks) stays in TypeScript until the features' columns (slice 20): reading each feature's
  property across the wasm boundary at every `setTime` would be slower, and one live implementation is kept: its Rust
  version is written with that slice.

- The graphic engine's `SpatialTree<C>` holds each node's content (`content[node]`, `C` chosen by whoever holds the
  tree) and `Streaming<C>` takes it on `loaded` (given back when no request waits for it), lets it go itself on
  `unload` (the engine's memory budget) and hands every content let go back in its work (`Work::released`) to be freed
  after the frame. The vector tiles are the contents of their nodes, the streaming held by the scene's vector layer
  during the transition (its parked tiles gone); a tile uploaded after the frame's traversal is drawn by that frame
  (`Streaming::show_loaded`).

- The frame function runs an upload step after the tiles' selection (`renderer::frame::upload`,
  `FrameSource::upload_next`: one tile at least, then up to `UPLOAD_MS`), where the vector tiles' buffers are made by
  the graphic engine (`renderer::tiles::{ReadyTile, UploadedTile}`) from the packed tile (`Packed::ready`); the circle
  `Point` and `split` moved to the graphic engine. The hosts no longer upload the vector tiles in their draw.

- The vector tiles' draw list made by the graphic engine (`renderer::tiles::list_draws`, over each tile's
  `DrawnTile`), with its sublayers' rules at the frame's zoom (`sublayer_at`), their uniform slots (`SublayerSlots`,
  `own_slots`, the street glow) from the camera's values given each frame (`TileFrame`); its characterization
  `tests/fixtures/vector-draws.json`, recorded on the scene's list before the move. The flat fills' ids the effects
  read are picking draws of the list (`TileFills` in `Pass::Pick`), on wgpu and now on Metal, in the style's order:
  wgpu's own pipeline and pass for them are gone, with its vector layer's `Deref` to the scene's.

- A vector tile layer's tasks held by the layer (`isard_layers::vector_tiles::layer::VectorTileTasks`: its `Tasks`
  host, the style's versions, the tiles to restyle, a frame's work dispatched from each node's key and whether its
  source tile is held); the legacy engine's `VectorTileTasks` is gone. What a host asks of the vector layers is one
  trait implemented for the map (`isard_engine::vector_tiles::VectorTileMap`): the native application's `MapTarget`
  lost its five vector methods and their two implementations, wgpu's native-only vector methods are gone
  (`Engine::vector_tiles` instead), each host making only its layer. The source tile a tile is cut from is computed in
  one place (`vector_tiles::source::source_tile`).

- The camera is `isard-map`'s (`isard_map::camera`, slice 7.1): its state and its `Pose`, the view of a frame, the
  globe, the flat views of a projected CRS, the first person, rays and the ground under a point, framing a box, the
  eye kept above the ground and the uniforms the renderer reads (`view_uniforms`), moved from the legacy base with
  their unit tests and their PROJ contract (`crates/domain/map/tests/proj.rs`); Web Mercator's `mercator`, `lon_lat`
  and `unit` are `isard_geodesy::crs`'s. The legacy crates import them directly; nothing changes for the page or the
  native app.

- How a view sees the Web Mercator tiles is `isard_map::camera::tiles`'s (slice 7.2): `TileId`, the relief's tops,
  `TileMeasure` and `StreamedTiles`, what the vector tiles' streaming traverses with (the engine's `TileView` is
  gone). One frustum test, `isard_graphic_engine::streaming::Frustum` (`View::frustum`, `reaches_points`, `cover`),
  written once for the 3D Tiles, the point clouds, the models, the tiles in view and the relief's blocks in place of
  `frustum_planes` and the copies of the test.

- The navigation is `isard-map`'s (`isard_map::navigation`, slice 7.3): the user's gestures (drag, zoom at a point,
  turns round a pivot), who placed the camera last, the relief it follows and its eye kept clear, characterized first
  on the legacy code (`crates/domain/map/data/camera-trajectories.json`, `crates/domain/map/tests/navigation.rs`). It
  asks the relief's altitude of the map (`isard_map::ground::Ground`) and the depth copy and the probes of the
  renderer (`navigation::Probes`); one `Navigation::follow` before each frame replaces the copies of the page's and
  the native app's hosts (the native app now gives the application's pitch and zoom back after the collisions, as the
  page did). The camera's view is computed once per frame (`Navigation::update_views`) instead of three times.

- The camera's flights are `isard-map`'s (`isard_map::navigation::flight`, slice 7.4): `easeTo`, `flyTo` (van Wijk and
  Nuij's path, as MapLibre's) and `fitBounds`' move are advanced by the navigation at each frame, on the page and in
  the native app alike, checked against the trajectories of the TypeScript animations they replace
  (`crates/domain/map/data/camera-trajectories.json`'s `flights`, `crates/domain/map/tests/flights.rs`). The engine's
  `easeTo`, `flyTo`, `stopFlight` and `flying` replace `preload` and `clearPreload`: a flight loads its destination's
  tiles itself; a gesture, `setCamera` or another animation stops it, and a flight started while the page's animation
  (`map.animate`) runs replaces it, as before. An application's `easing` is sampled (129 values) and followed in
  straight pieces. `util/animation.ts` and the native profile's own ease are gone; the native app gains the flights
  (`MapTarget::move_to`).

- The camera's requests are read in `isard_map::navigation::requests`, natively compiled and tested: a partial camera,
  an ease's or a flight's options and their defaults, `fitBounds`' box, padding and the choice of a jump, an ease or a
  flight; the page's exports only convert its values.

- The user's controls are `isard-map`'s (`isard_map::navigation::controls`, slice 7.5): the camera a key asks for, the
  wheel's eased zoom, a fling's inertia, the touch's two fingers (pinch, turn, pitch), the street-level drag and
  wheel, and the street-level flight (W, A, S, D, E, Q), stepped in the engine's frame for the page and the native
  app. Their rates are constants there (`ROTATE_RATE`, `TOUCH_PITCH_RATE`, `GESTURE_THRESHOLD`, `SHIFT_FLY`,
  `LINE_PIXELS`, `NOTCH_LINES`, `EYE_ZOOM_RATE`) and the page, the native app and the Metal window hand over raw
  values (pixels, lines or notches, Shift, the fingers' moves), tested against the page's recording
  (`crates/domain/map/data/camera-trajectories.json`'s `controls`, including `touch` and `street`). The engine's calls
  are `grab`, `drag`, `release`, `wheel(deltaY, deltaMode, …)`, `turn`, `twoFingers`, `zoomBy`, `key` and `flyKey(…,
  shift, speed)`; `ui/interaction.ts` and the native app only read their events. Natively, the keys now ease over 300
  ms as on the page, + - and 0 zoom and face north, a trackpad's scroll follows the fingers below 40 px as in a
  browser, and W, A, S, D, E, Q fly the street-level eye while held (Shift four times as fast), the flight stopping
  when the window loses the focus.

- The native `--backend metal` window moves the camera, by mouse and by touch, through the same controls as wgpu and
  the page (its own rates, without easing nor inertia, removed): inertia, the wheel's eased zoom, the eased keys, a
  right drag turning round what it grabbed, the trackpad's pinch and rotation, the two fingers' gestures; a test
  drives both backends with the same events. The gestures' calls with their surfaces are `Navigation::{drag, wheel,
  key, fly_key, step_controls, stand, turn, two_fingers, pinch}`, shared by the engine and the Metal window; the
  navigation's bookkeeping is private and read through small methods (`flying`, `held`, `grab`, `release`, `zoom_by`,
  `stop_flying`…).

- The map's camera methods (`getCamera`, `setCamera`, `easeTo`, `flyTo`, `fitBounds`, `getBounds`, `getFirstPerson`,
  `setFirstPerson`) are declared in Rust (`isard_map::navigation::api`) and generated into `GeoMap`'s base by
  wasm-facade: the engine takes the page's values as they are (a partial camera merged, the options' defaults, an
  application's easing sampled, the box framed and the move chosen, all in Rust). Their option types (`Camera`,
  `AnimationOptions`, `FlyToOptions`, `FitBox`, `FitBoundsOptions`, `FirstPersonView`) are generated from the same
  Rust structs into `types.api.ts` and re-exported by the engine's declarations, not written twice. `map.firstPerson`
  gives way to `map.getFirstPerson()` and `map.setFirstPerson()`, the street-level eye kept by the navigation;
  `fitCamera` is gone (`fitBounds` frames through `Navigation::framing`). Natively the profile's camera is a `Pose`.

- Python: the camera's methods are generated from the Rust declarations, their options as keywords: `m.fly_to(center,
  zoom=…, duration=…, curve=…, speed=…)`, `m.ease_to(…)`, `m.set_camera(…)`, `m.fit_bounds(box, padding=…, pitch=…,
  max_zoom=…, fly=…)`, `m.set_first_person(lon_lat, height=…, bearing=…)`, `m.get_camera()`, `m.get_bounds()`,
  `m.get_first_person()`; `duration` now goes to the page in the options object. The generator refuses a Python method
  that returns a value and takes parameters.

- During a custom layer's draw `map.getCamera()` no longer works (the engine is borrowed): read `frame.camera`, which
  is the camera of the frame.

### Fixed

- A description's data given by URL (`map.load`, `map.setSpec`, `GeoMapOptions.layers`) is asked for with the page's
  rules: `setRequestHeaders` adds its headers and `setAllowedOrigins` refuses it; both were ignored. An error status now
  reads `isard: <url>: HTTP <status>`, as every other request's.
- A background taken out of a description (`map.setSpec`) goes back to the body's own color: black off the Earth, where
  it took the Earth's light grey.
- `isard/vite` copies `decoder.page.js`: in a production build, a map with `workers: false`, or in a browser without
  workers, could load no 3D Tiles, point cloud nor model.
- A polar stereographic of `+lat_ts=90` keeps its `+k`: a UPS as PROJ 4 wrote it (`+lat_ts=90 +k=0.994`) was placed up
  to 4 km too far from the pole.
- A point cloud whose WKT gives no code to its projected CRS no longer takes its base CRS's, its metres read as degrees:
  Lambert-93 is known by its name, another CRS is to be given (`crs`).
- A 3D Tiles volume centered on the Earth's axis or center has a latitude and a height; they were not numbers, and its
  tile was never refined.
- GeoTIFF: floating point samples differenced horizontally (`PREDICTOR=2`) are read (only the first column of each tile
  was right); a no data of 32-bit floats is found whatever its decimals (`-9999.9`, `-3.40282347e+38`); a fourth band
  (or a second one beside a grey) is transparency only when the file says so (`ExtraSamples`), so that an orthophoto of
  red, green, blue and near infrared is opaque; 16-bit floats and 64-bit integers are refused with a message instead of
  read as other numbers.
- NITF: an image of a compression not read (JPEG 2000, `C8`) is left out with a warning naming it instead of drawn as
  noise, the file's other images drawn; it is an error when the file has no other, or when `images` asks for it.
- 3D Tiles: a tile's transform scales its geometric error, as the specification asks: a model in millimetres (its root
  scaled by 0.001) was refined to its leaves, one scaled up stayed coarse. A tile of several contents draws the first
  one isard reads, where an unread one listed before it (`.geojson`, `.gltf`) left the tile empty.
- Vector tiles: polygons whose rings turn the other way (a version 1 tile's) are drawn, their holes cut, and their trees
  planted; they vanished, or showed their hole only.
- MapLibre styles: `in` and `index-of` seek a missing value as "null" in a text, as MapLibre: `["in", ["get", "class"],
  "motorway trunk"]` kept every feature without a class.
- A tile refused by its server (400, 401, 403…) is no longer asked three times in a row at each try, only once; it is
  still tried again after a pause, longer at each refusal (30 s at most), so that it comes back once the page has given
  new credentials (`setRequestHeaders`). The tiles and the styles' files share one rule (408, 429 and 5xx may pass).
- Eye-dome lighting (`edl: true`) in an orthographic view reads the depth as parallel rays write it: a cloud turned
  nearly black at every small step. Its points sized by their spacing (`sizeMode: 'adaptive'`, the default) are there as
  large as in perspective at the center of the view; they all took the largest size.
- glTF models: a material's `baseColorFactor` and the points' `COLOR_0` are linear, as the specification says, and are
  encoded for the screen: an untextured model was drawn too dark and too saturated (a factor of 0.5 as 128 instead of
  188). The built-in trees, lamps and furniture keep their look: their `colors` are, and are now documented as, the
  colors the screen shows (sRGB), as they were drawn. COLLADA and IFC models are drawn as before.
- Vector tiles past zoom 19: roads, and every size and color a style makes follow the zoom, reach what the style says at
  zooms 20 and 22 (OpenFreeMap's Positron drew its minor roads 14.6 px wide for 20 at zoom 20). A style still
  changing past zoom 20 (a color past 19) is followed between these zooms, approximately at 19.
- MapLibre styles: `get` and `has` look into the object given as their second argument, a table written in the style
  (`["get", ["get", "class"], ["literal", { "park": "#0a0" }]]`): they read the feature's property of that name, so that
  the table's colors never showed.
- 3D Tiles: a tile's `viewerRequestVolume` is read: it is asked for, drawn and refined only while the camera stands
  inside (the rooms of a building, in the specification's own example), the tile it replaces drawn whole until then
  (as Cesium does: of several such rooms, until it stands in all of them); it was drawn from any distance.
- The wind in the streets (`addStreetWind`) keeps the courtyards of buildings whose rings turn the other way open; they
  were filled as buildings.
- Raster and vector tiles left unasked: when the answers to the last requests allowed at once all came between two
  frames (from a cache), or all failed, the map said it was loaded and the rest was asked at the next gesture only. The
  streaming now says that it is to be updated again (`Streaming::needs_update`) and a frame is asked for.
- A retry due after a tile of 3D Tiles or a chunk of a point cloud failed during a move is asked for once the camera is
  still (`streaming::NextUpdate`); it waited for another gesture.
- Natively, what a thread finishes (a 3D Tiles tile, a point cloud's chunk, a vector tile, a model's file) asks for the
  frame that shows it, and what still loads when the camera moves asks for the frame that finds it at rest: the window
  draws only when asked, and a point cloud or a tileset stopped half loaded until a gesture.
- Picking with two 3D Tiles layers on the map (`pick`, the hover): a coarse tile one layer draws while its finer
  tiles load was not picked where another 3D Tiles layer drew, the layer behind answering instead. The picking pass
  is now drawn by the renderer every backend shares, which clears the tiles' levels between two layers.

- The camera a map starts with is no longer a move: the first frame counted as one, so the vector tiles' requests
  waited the camera still (`MOVING_MS`, 100 ms) at the map's start, and for ever under a clock that does not go on (the visual
  tests' frozen cases: `models` drew no ground under its vector basemap).

- A first raster layer on the ground with nothing to show (its tiles all missing, as a style's `ne2sr` answering 404)
  no longer takes the place of the relief's ground: no draw of it, the ground drawn alone as when no raster layer is
  first.

- Without relief, the camera settles on the 3D Tiles floor under its center before the map is idle: a floor
  measured while tiles loaded, asked again once they were all there, is no longer dropped while the first measure is
  on its way back, and `whenIdle` and `'idle'` wait for that measure (as MapLibre's `idle` waits for every tile).
  Before, a quiet map stopped on the floor of coarser tiles and moved later, at the next frame anything drew.

- A map without vector tiles (`basemap: 'none'`) reads the tiles of its files in its workers: each worker is told where
  the modules are as its pool starts it (the `modules` message), where only a vector basemap said it, so that a COG's
  or a NITF image's tiles failed and were asked again without end. The first tile of a file that cannot be read is now
  said on the console (`isard: <file>: a tile could not be read`), once per file.
- A basemap's text along a line is no longer anchored where the line comes in from the next tile, its text following
  a line of no length (drawn flat, across its street, near the camera in a tilted view): as MapLibre's `resample`,
  a text along a line is placed only where it fits on the line both sides of its anchor.

- A calibrated panorama's `heading` counts from true north, as documented: the file's heading in the CRS's grid plus
  the grid's north there (`gridNorth`), as its images already were (#508). The starting view of `enter()` turns by that
  convergence (some 0.5° in Paris, 5.4° at Brest in Lambert-93).
- `pickFeature` and the hover on a vector tile layer named another feature when a tile was loaded or let go between
  the picking pass and its answer: the page numbered the features again at the answer. The answer now keeps the
  numbering of the frame the pass was drawn with.

- The benchmark's GPU memory: an image given to WebGL's `texImage2D` (its 6-argument form) was counted as a texture
  of 6408 × 5121 texels, its format and type taken for its size.

- 3D Tiles, Gaussian splats and models drawn again in Firefox with WebGPU: the splats drawn off the frame left group
  2 of their pipeline layout empty, which Firefox refuses (Chrome accepts it); an empty group takes its place. A
  WebGPU call that throws while `addTiles3d` makes the 3D Tiles' pipelines is now an error of that call: the engine
  stays usable, where it was left borrowed and every later call failed with "recursive use of an object".
- The OGC API - Features and Vector tiles in another grid examples drawn again: ldproxy's demonstration of the
  vineyards they read (`demo.ldproxy.net`) no longer answers. They read North Rhine-Westphalia's cadastre as OGC APIs
  (`ogc-api.nrw.de`, Geobasis NRW, dl-de/zero-2-0): a district's municipalities by a CQL2 filter, Cologne's land use
  from vector tiles in UTM zone 32N (`AdV_25832`), in their five versions, the guide's and the Python reference's
  snippets with them.
- The mobile app's examples: its build read their list from the VitePress config, which no longer holds it, and found
  none; it reads the documentation's catalog.
- The native app on iOS 27: it stopped at launch, iOS 27 requiring the scene lifecycle (`UIScene`) that winit 0.30
  does not adopt. The app declares one scene in its `Info.plist` (`UIApplicationSceneManifest`) and its delegate
  gives it winit's window (`apps/native/src/app/scene.rs`); iOS 26 and earlier unchanged.
- The globe drawn again on Firefox's WebGPU (the globe, moon, mars and wind examples showed nothing: "Buffer is bound
  with size 128 where the shader expects 144"). The backdrop's three materials shared one layout of undeclared size,
  and Firefox checked the globe's draw against the size of space's uniforms, drawn before it. Each now has its own
  layout declaring its uniforms' size, checked once when its pipeline is made, and a test compares that size with the
  one its WGSL declares.
- A vector tiles' layer (`vectors()`) over the relief no longer leaves a still map loading for good: while its lines
  wait for the GPU to sort them by their parts (one tile a frame, read back) or its fills for the relief's ground, it
  asks for the next frame itself. Without a move of the camera, the map never became idle, and its `ready` never
  resolved (the `vector` example's water stayed in its style's grey at `#relief` instead of turning blue).
- The streets of a vector style over the relief at the deepest zooms (`vectors()`, the camera close to the ground and
  tilted): a piece of a line whose end lay behind the eye was left out whole, so the streets under the camera vanished
  (their labels kept) while MapLibre draws them. Its part in front of the eye is drawn (`eye_span` in the lines'
  shaders, the lines of `addLines` too). Their width is taken against the center at its altitude, not
  the sea level under it: over Paris at zoom 22 the streets were four to six times as wide as the style says.
- Lines of `addLines` draped on the relief (a CRS grid, range rings) no longer lose pieces on a still map. Two causes.
  The layer waited for the relief to settle and for the GPU to read back its pieces' parts, but asked for no frame
  meanwhile: on a still map the pieces stayed as first sorted, on the flat ground of the first frame, one part each,
  cutting under the hills. And the frame that took a sorting in had already listed its draw: it drew the pieces in their
  new places with the old buckets, some in fewer parts than they need, hidden under the relief, and no frame followed.
  The layer now asks for its frames while it waits, and takes a sorting in before listing its draw. The visual tests'
  `airspace` and `overseas` failed now and then on that; `overseas`'s baseline is drawn again, its grid's lines
  following the relief.
- A street labelled many times over in the vector basemaps (rue de Rivoli in the Paris examples): a tile cuts a street
  at each crossing, each piece long enough got its own label, and its sidewalks of the same name theirs. As MapLibre
  does, the lines of a symbol layer with the same text are joined end to start within the tile before the texts are
  placed along them every `symbol-spacing` (`mergeLines` in `decoding/basemap/lines.ts`), at MapLibre's places
  (`getAnchors`): each line cut to the tile, one from the neighbouring tile labelled from half a spacing past the tile's
  edge (a whole number of spacings when the tile is drawn deeper than its data's zoom), one that starts in the tile as
  soon as its text fits, a short one at its middle; road shields along their lines every spacing too, no longer once at
  the middle. The texts are measured by their font's glyphs, as MapLibre shapes them (the worker reads the advances of
  the style's glyph ranges): guessed from their number of characters, a street's name was placed a few units short of
  fitting. Checked against MapLibre GL JS drawing the same views from the same tiles: « Rheinufertunnel »,
  « Rathausbrunnen » and L 111 back in `ogc-grid`, « Louvre - Rivoli » in `ortho-city`. The engine's placement then
  leaves out a text within half a `symbol-spacing` of the same text already shown on the screen in the layer (MapLibre's
  `anchorIsTooClose`, here on the labels shown, across tiles): a place that loses to another label, or does not fit its
  line, or lies just off the screen, hides nothing, so a name is not lost for it (« La Loire » in the `vector` example).
  Each label sends the engine its text's number and that distance (`LABEL_FLOATS` 37 → 39); the symbol layers of the
  public API have no such limit, as MapLibre's. The application's symbol layers (`addSymbols`, the labels of the grids
  and of the tactical symbols) are drawn and placed over a basemap's labels, whichever came first
  (`map/layer-stack.ts`): the basemap's shields and street names never take their place (the shops of the `mall`
  example).
- A `.prj` on a datum other than WGS 84's (ED50, OSGB36, Tokyo, Belge 1972, a shift to WGS 84 not of zeros) is no
  longer read as WGS 84, a hundred metres or more off, nor one in US feet (a State Plane) as metres: `crsOfWkt` returns
  undefined for them (`registerCrs` names them). A GeoPackage's CRS written latitude first is no longer read swapped.
- A point cloud's CRS read from its WKT is its projected CRS's own code, never a code of its parts (a datum's, a
  method's).
- MGRS: `fromMgrs` refuses two groups of digits of unequal lengths, a square outside the band it names, the zones
  32X, 34X and 36X, and says the polar caps' (UPS) are not read; `toUtm` and `fromUtm` refuse a zone out of 1 to 60.
- The MGRS grid: a view across the antimeridian draws the zones past it; a view across the equator labels its lines
  south of it by their square's kilometres (48, not -52); far out, band X named once.
- A CRS grid whose `spacing` is not a positive number throws instead of looping; a CRS an application converts that
  throws fails the grid (`ready` rejects) instead of drawing its points in degrees as metres.
- The orthophotos past France's border (Mont Blanc's Italian side) drawn as the coarser imagery rather than white
  areas: the Géoplateforme's WMTS pads the tiles its coverage's edge crosses with white, and such a tile (a run of 32
  white pixels along an edge, from level 13) now counts as no tile, its ancestor standing in. Its edges are read off
  the page's main thread, natively from the decoded image and in a browser by the decoding workers, which decode those
  tiles (`decodeImage` of the pool `setTileLoader` takes); the rule is the engine's, one for both. The Géoplateforme's
  blank tiles are known to the engine, one list for the web and native, whatever builds the WMTS URL
  (`geoplateformeWmts` no longer sets `blankTiles`).

- Shift pressed or released mid-flight at street level changes the flight's speed at once again, as before the
  controls moved to `isard-map` (every key event gives the speed, Shift's own included); recorded from the former
  TypeScript in `crates/domain/map/data/camera-trajectories.json` (`controls.flight.shift`).

- The `move` events and a custom layer's `frame.camera` give the camera drawn in the frame, a flight's step included,
  instead of the one of the frame before: the moves are told once the frame is drawn, from the navigation's key of the
  camera (`cameraMoved`), and the engine hands the custom layers their camera with their targets.
- A vector style sent to the workers copied the engine's whole memory to each of them; only the style is sent now.
- With `workers: false`, the downloads of the jobs run in the page (a 3D Tiles content, a model layer's file) follow
  the page's request rules (`setRequestHeaders`, `setAllowedOrigins`), as in the workers: the page's decoder gives
  them to its bundle before a job when they changed. A point cloud node's request the workers cannot stop is said
  instead of ignored.
- A vector basemap's labels in a font whose glyph ranges name their font stack (the Géoplateforme's Source Sans Pro)
  lost the first glyph of each range: the page's reader skipped a named field one byte short, so the space took a
  quarter of an em instead of its own advance. Tested against MapLibre's reading of two recorded ranges
  (`tests/fixtures/glyphs.json`, `bun scripts/test/glyphs-fixture.ts`).
- The trees, street lamps and furniture of a vector basemap held the main thread while the map moved (`trees`: 44 ms
  of main thread a frame, 66 long tasks over a drag): every frame each model layer worked out again, for a hundred
  thousand instances, their Mercator positions and their latitudes' cosines to pick those in view, twice with a sun.
  Their spheres are now kept while the instances and the relief under them stay the same
  (`isard_layers::city::models::InstanceSpheres`), the camera's picked once a frame, the sun's merged with it, and the
  instances' matrices built in three by three: 18 ms a frame and half the long tasks' time, measured under load.
- A label's glyph packed at the top or left edge of the glyph atlas had its border smeared outwards (the sampler
  clamped at the edge read the glyph's own texels instead of the blank around it), thickening its halo by up to half
  a texel: the atlas keeps a blank row and column along those edges, as between its glyphs
- A page of the ground with nothing under the vector layers drawn into it is cleared before they draw: it kept what its
  place in the GPU's memory held before, a former tile's or a former style's drawing.
- A vector basemap's labels (`VectorTiles.labels`) come with the tiles of the vector layer of the same tiles that draws
  its fills and lines (`vectors()`), as MapLibre's layers share their source's tiles: each tile is asked of the workers
  and cut once, where a second engine layer asked for every tile again for its labels alone (`models` 68 tasks for its
  first image, now 36; `buildings` 24, now 13; `vector-3d` 25, now 13). The tiles' tasks wait for the labels'
  sprites; they no longer wait for their labels' glyphs: a tile whose fonts are still downloading is drawn at once and
  a labels task of its tile brings its labels (first basemap image on Fast 4G: `basic` 4.82 s, now 4.08 s as on main;
  `buildings`' basemap whole at 7.67 s, now 5.48 s, main 5.74 s), and a task's glyph ranges download side by side, not
  one after the other. Without such a vector layer (labels alone, or added
  before it, or that layer removed), the labels keep a layer of tiles of their own.
- Two 3D Tiles layers on the same map draw again (the `swipe-mesh` example): the second one's tiles in the scene's depth
  needed the stencil the first had marked cleared, in a pass that could not clear it, and the engine stopped at the
  first frame showing both (`RuntimeError: unreachable`, then a black page).
- A 3D Tiles layer whose root tileset is not at its URL (404, 410, 204) says so in the console and asks for it again
  after a growing pause, as for any other failure; it stayed empty without a message. Gaussian splats of a tile that
  the GPU cannot hold are said in the console too.
- An error nobody caught in a decoding worker (a trap of one of its wasm modules after a download, while a tile is cut)
  no longer leaves the worker running with that module in no known state: the worker is stopped, the tasks it was
  running fail, and the next task sent there starts another in its place, given the layers' styles again. The engine
  asks the failed tiles again. The elements of an IFC model whose file that worker kept are picked without their
  properties until the model is loaded again.
- A shader layer's texture of which a region is updated from a negative position is refused, where the region could be
  taken for one inside the texture.
- 3D Tiles over a raster basemap with a small memory budget (a phone's 256 MB) settle: the tiles were unloaded and asked
  again without end, some 80 requests a second, the layer being told a larger budget than the one the map enforces.
- Natively, the labels of a style without `glyphs` are drawn, with OpenFreeMap's glyphs, as on the page.
- Natively, a view tilted toward the horizon shows the buildings of its distant tiles, as the page does: vector tiles
  of every level are streamed, a style layer's `minzoom` judged by the map's zoom alone.
- Style expressions, of the feature layers and of the vector tiles: a property a feature does not have, given to an
  operator that needs a number, a text or a truth, is an evaluation error, as in MapLibre: arithmetic, `<` and the other
  comparisons of order, `!`, `all`, `any`, the tests of `case`, `interpolate` and `step` (legacy functions included),
  `rgb`, `upcase`, `downcase`, `length`, `slice`… The feature then takes the default value of the property styled,
  whatever is around the error (a `coalesce` does not catch it, a failed `number` or `to-number` neither), and a filter
  leaves it out; it counted as 0, false or an empty text. Legacy filters (`["<", "lanes", 2]`) are unchanged, and so is
  an operator isard does not know (`within`, `is-supported-script`): no value, false in a condition, the rest evaluated,
  where a missing property is an error too.
  A map changes where its data lacks a property its style reads without a fallback:
  - `"fill-opacity": ["/", ["get", "height"], 24]` hid a building without `height`, now opaque;
  - `["interpolate", ["linear"], ["get", "population"], 0, "#fff", …]` gave the first stop's color, now black, a
    color's default;
  - `["case", ["<", ["get", "lanes"], 2], 1, 3]` gave 3, now the default; the filter `["!", ["get", "tunnel"]]` kept a
    road without `tunnel`, now left out (`["!", ["to-boolean", ["get", "tunnel"]]]` keeps it);
  - in a feature layer, `radius: ["get", "size"]` gave 0, now 5, a line's `width` 1, a circle's `strokeColor` white; a
    volume's `color` `#1c7ed6`, its `outlineWidth` 1.5; its `outlineColor` without a value is its color, no longer
    black; a volume whose floor or ceiling has no value is still not drawn, its `ceilingReference` is `'sea'`, no longer
    the ground;
  - a building's `color` without a value is `#e4e1dc`, no longer black; its `roofHeight` is what its slopes make, no
    longer 0, which flattened it; one whose `height` has no value is still not drawn;
  - a label's `haloColor` without a value is white, no longer black.

  A function of a feature layer's style that gives `null` or `undefined` for a feature takes the same defaults; a
  volume's `floor`, `ceiling`, `radius` and `width` still read `null` as 0.

  `["coalesce", ["get", "lanes"], 0]` around the property gives the former value.
- `addMilitarySymbols` and its `setData` threw when the `sidc` expression gave no value for one feature, or a number:
  a feature without a value now has no symbol and the others are drawn, a number is read as its text. The provider is
  not asked for an empty code.
- The sprites of a style of which one failed to load, loaded again by a later layer of the same `VectorTiles`: its images
  are given to the map too. Its labels named them, but their icons stayed missing.
- Natively, a style's sprites are loaded as on the page: only for labels that show icons, the plain files asked at once
  when a server has not the `@2x` ones. A request without an answer, or that the server fails, is asked again twice; the
  sprites still missing are said.
- A `layers` or `streets` function of `tiles.vectors()` that throws is reported in the console, and the layer asks for
  no tile. It was silent, and with `streets` the layer's tiles were still asked for.
- A feature's date (`time`) in text is read with slashes (`2020/03/07`), a signed year (`-000044-03-15`) and a zone
  without a colon (`+0200`, read as 200 hours before), `GMT` or `z`; digits past four without a separator (`20200307`,
  `-631152000000`: milliseconds in text) are no year any more, which hid the feature until then, nor two dates (an
  interval, `1900-05-10/1950-05-10`) their first one.
- 3D Tiles whose `featureColor` throws, or answers for too few features, show again the features their dates hid once
  `time` is removed; and many tiles crossing a date at every frame are each colored again in turn, not the first ones
  only.
- `setTime` ignores an invalid `Date` and a number that is not finite, as the clock's range and steps do: the map's time
  became `NaN`, for every layer that follows it. A map created with one starts at the present time.
- The times of a NetCDF file in units since a date of digits alone (`days since 19700101`) are read, as UDUNITS reads
  them: they were in the year 19,700,101.
- A vector basemap's labels whose `layers` function throws (`VectorTiles.labels({ layers })`) say so once in the console,
  as `vectors()` does; they were missing without a word.
- Altitudes in Corsica are raised by its own geoid grid (the IGN's RAC23, to NGF-IGN78, every node kept): they took the
  edge of the mainland's and stood 0.9 to 3.7 m too low (3.2 m at Corte) under ellipsoidal data. Files prepared there by
  `isard heights` are to be made again, from the original file (a converted one would be corrected twice): heights 0.9
  to 3.7 m too low with `--to ellipsoidal`, altitudes as much too high with `--to altitude`, and nothing says so when
  they are loaded. The grid fades in over 1.6 km at its edges: at sea, and over the north of Sardinia.
- An ellipsoid a metre or more from WGS 84's is refused even with a null `+towgs84` (or `TOWGS84` in a `.prj`), as other
  datums are, rather than its latitudes taken as WGS 84's (91 m away on International 1924, 21 km on a sphere).
- `wmtsGrid` reads the corners of EPSG:4258 and EPSG:4171 latitude first, as EPSG:4326's, and those of the UPS zones
  (EPSG:32661, 32761) northing first: such a WMTS (the Spanish IGN's in ETRS89) asked for the wrong tiles.

### Removed

- The vector tiles layer's `raster()` (a raster layer made of a vector style, drawn with Canvas 2D in the workers), its
  `VectorRasterOptions` and the React `<Raster>`, and the option `basemapTileSize`: a vector layer is already draped
  over the relief, its fills and lines drawn into the ground's pages by the engine at every quality. Add the layer
  itself instead (`tiles.vectors({ layers, extraLayers })`, `<Geometry>`); its opacity is the layer's (`opacity`, `setOpacity`), its zoom
  range goes in its style layers (`minzoom`). The draped raster tiles of the `'medium'` and `'low'` qualities are gone with it: those qualities keep
  their other effects (resolution, shadows, tiles' reach, caches) and draw the style as `'high'` does. The Canvas 2D drawing stays for the masks of a raster layer made of vector tiles
  (`RasterMask`).

- `isard-react-native` (`packages/react-native`), its examples (`examples/react-native/`, the `.react-native` cases of
  the visual tests) and its pages of the site (`docs/mobile/react-native/`). The package was a WebView wrapping the
  web build (a page's script, a bridge of JSON messages, the names of isard's methods made again at each build), not a
  binding of the engine: every change of the API had to be carried across it, for a map no faster than the browser's.
  A React Native binding over the native engine may come later, in a repository of its own. The versions on npm stay
  there; an app shows a map today as `apps/mobile` does, isard's page in a `react-native-webview` WebView. The
  messages' page it shared with the notebook widget now lives in the Python package (`packages/python/js/`), and an
  example has four versions (TypeScript, React, Python, web component).

- `parseCsv`, `parseWktGeometry`, `parseGpx`, `parseKml`, `parseTopoJson`, `parseShapefile`, `loadShapefile` and
  their types (`CsvOptions`, `ShapefileOptions`, `TopoGeometry`, `Topology`), from `isard` and `isard/formats`: the
  feature layers read these files (`data: { url, format }`). `isard/formats` keeps `crsOfWkt` and `parseKlv`.

- The workshop's katas: the Exercises page of the contributor guide and the `katas` skill. Their gaps are closed in
  the code instead: the geodesy one as a test of `enu` (east, north and up a right-handed orthonormal frame at the poles
  and on both sides of the antimeridian), the style expressions with the MapLibre style's port.
- The WebGL2 fallback: on the web, isard draws through WebGPU only. Where a browser gives no WebGPU adapter,
  `GeoMap.create` rejects once with `isard: WebGPU is not available…`, before the engine is downloaded. Gone with it:
  the `isard_webgl2_bg.wasm` module and its bindings (1704 KB gzipped, which a browser without WebGPU loaded), its
  package export and its copy by `isard/vite`; the `renderer` and `webgl2WasmUrl` options of `GeoMap.create`,
  `GeoMap.renderer`, `MapReport.renderer` and its `webgl2` cause; the `recovery` field of the `gpulost` event (each
  device lost makes the next engine lighter, the low quality and half the GPU memory budget; see `restored` below); the
  immersive sessions on `XRWebGLLayer` (`Engine.renderXr`: a session needs `XRGPUBinding`); the splats sorted on the CPU
  in the decoding workers (`sortSplats`, `forgetSplats`, `SplatCenters`: the GPU sorts and projects them), and with them
  the engine's `TileExtra` and the backend's sorts in `isard_engine::tiles3d`; the canvas's `webglcontextlost` handling.
  `isard-wgpu` has no `webgl` or `webgpu` feature (WebGPU always on in WebAssembly), its shaders' tests no GLSL
  translation, and the vendored `wgpu-hal` patch of the GL backend is gone (`wgpu-hal` 30.0.2 from crates.io). `bun run
  port`, `perf`, `perf:main`, `profile`, `bench` and `feature-colors` lose `--renderer=webgl2` and the WebGL2 runs. The
  engine's module 1.5 KB lighter (825.0 KB gzipped), the 3D Tiles module 1.4 KB, the decoding worker 0.6 KB.
- The engine's `setVectorTile` (a vector tile's geometry made ready for the GPU on the main thread, when the vector
  tiles module could not): a tile always comes ready from the workers (`setVectorTileMesh`), a trap of the module an
  error of the tile, asked for again. Gone with it: the worker's TypeScript cut (`decoding/basemap/geometry.ts`'s
  `overzoomed`, `simplifyLine`, `roofOf`), the module's `tessellateVectorTile` and `VectorStyle.raised`, and the
  former base's cut of the native application (`isard_core::cartography::vector_tiles::cut`).
- `TERRAIN_TILES_ATTRIBUTION`: the relief's credits come from the engine with the relief (`isard_layers::relief::presets`).
- The 3D Tiles' cache of decoded tiles on the CPU (#448): the map option `tilesCache`, the engine's
  `setTilesCacheBudget` and the `cachedMb` of a 3D Tiles layer's `stats()`. A tile unloaded from the GPU past
  `memory` and seen again is downloaded (from the browser's HTTP cache when its server allows it) and decoded again,
  as CesiumJS, 3DTilesRendererJS and loaders.gl do (decision D2 of slice 20).
- `VectorTiles.extrusions()`, its options `VectorExtrusionOptions` and React's `<Extrusions>`: the buildings of
  vector tiles are a `fill-extrusion` layer of `vectors()`, as in MapLibre (the style's, or one given in
  `extraLayers`); the basemap workers' `polygons` job with them.
- `treeModel` and `coniferModel` (the trees' glTF binaries the page made): `addModels({ builtIn: 'broadleaved' })`
  and `'conifer'` draw the same trees; `TreeColors` is still exported, for `addTrees` and `VectorTiles.trees`.
- The former tile selection of the legacy core (`isard_core::view::tiles`, no caller left but its own tests and
  benches; its answers for the sources starting past level zero kept in `tests/fixtures/raster-tiles-from-a-level.json`),
  `isard_core::data`, and three TypeScript files nothing imported (`data/xml.ts`, `util/read.ts`, `util/gltf.ts`).

### Fixed

- A pan alone makes the vector tile layers choose their tiles again, and the model layers pick their visible instances
  again: both compared the view's matrix, which is of the local frame around the view's center and does not change
  when the center moves, so without relief the tiles entering the view were not asked for and the instances entering
  it were not drawn. The center and the world's size count in the comparison, as the rasters' do (tests
  `vector_tiles_follow_a_pan`, `models_follow_a_pan`).

### Fixed

- A walk among panoramas entered before the street's relief tiles are loaded (`panoramas.enter` right after the map
  is made) keeps the eye at the cameras: once the map has loaded what it shows, the eye's height is set again from the
  finer ground. The eye stood higher or lower by the difference of the coarse and the fine relief, depending on when
  the tiles arrived.

## [2.38.1] - 2026-11-23

With `isard-react-native` and `isard-map` (Python) 2.38.1.

### Fixed

- The Globe IGN example on the globe, as its name says: its preset (`ign-ortho-3d`) made it a flat map in Web
  Mercator; `projection: 'globe'` over it, in its five versions.
- The Vite plugin (`isard/vite`) copies the Draco and KTX2 modules (`isard_draco_bg.wasm`, `isard_basis_bg.wasm`):
  an application built by Vite failed on its first tile of Draco geometry or KTX2 images, their URLs pointing at the
  plugin's folder without them. A test holds the plugin's list to the modules the package loads. The release's SBOM
  lists the two modules' components too (`draco-core`, `basisu`, `ruzstd`).
- The documentation brought in line with the code: the architecture (the engine and the scene without a GPU, the
  frame walked from its graph, what is built natively, the directions done), the guides, the layers' pages (options
  and methods missing), the React, Python and React Native pages, the examples' pages; no page aimed at one team.

## [2.38.0] - 2026-11-23

With `isard-react-native` and `isard-map` (Python) 2.38.0.

### Added

- 3D Tiles in the native app, on wgpu and on Metal (#516): `isard-native --tiles3d URL` loads a tileset over the map
  (again for more), drawn the same by both backends (Lille's photomesh 0.00 % of the pixels apart; 120 fps over it on
  Metal). The 3D Tiles layer's loading is the engine's (`isard_engine::tiles3d`: fetched, selected, uploaded through
  its backend, kept within the budgets, web and native alike), wgpu's part its browser's uploads and the WebGL2
  fallback's splats.

- The native app on Metal without wgpu, on macOS and on iOS (#528): `isard-native --backend metal` draws the map from
  the same engine (`isard-engine`) and the same application code as through wgpu, the same frame to 0.02 % of the
  pixels (the relief, the orthophotos, the buildings, the sun and its shadows, the labels, the sky, the night).
  `bun run native:ios` builds it for the iOS simulator, installs it and launches it, full screen, one finger panning
  and two zooming and turning; a phone needs an Apple Developer account's signing (#540). The native app's requests
  run on 24 threads (8 before): after a fast flight over the orthophotos, everything in view loads in about 1.2 s
  (`--fly`) ([apps/native](https://github.com/IGNF/isard/tree/main/apps/native)).

- The native app as a Mac application (#540, its first part): `bun run app:macos` makes `target/dist/isard.app`, a
  universal binary (Apple Silicon and Intel joined by `lipo`), its `Info.plist` at the workspace's version (macOS 11
  and later) and its icon from the logo, signed ad hoc, and `target/dist/isard-<version>.dmg` with a link to
  Applications; made on demand on a Mac, `--upload` attaching it to the version's GitHub release. Not notarized yet: opened the
  first time with right-click → Open, or System Settings → Privacy & Security → Open Anyway
  ([apps/native](https://github.com/IGNF/isard/tree/main/apps/native#as-a-mac-application)).

- A command line, `isard` (`crates/tools`, #499): data prepared before the map by the computations the map runs.
  `isard reproject` turns GeoJSON or a GeoTIFF from one built-in CRS to another (longitudes and latitudes by default;
  GeoTIFF read and written in pure Rust, bilinear or nearest), `isard heights` moves altitudes to ellipsoidal heights
  and back by the IGN's geoid grids, `isard attitudes` turns a vehicle's panoramas to longitudes, latitudes and the
  true north (the map then turns and raises nothing), `isard proj-check` makes the projections' reference points
  again with PROJ and compares. `cargo run --release -p isard-tools -- reproject in.geojson out.geojson`; built and run
  in the checks (`bun run test:tools`). When to prepare and when to reproject on the fly: the guide's
  [data prepared before the map](https://ideal-adventure-zqn6y6p.pages.github.io/guide/prepare).

- The geoid overseas (#498): the IGN's grids of Guadeloupe (and La Désirade, Les Saintes, Marie-Galante), Saint-Martin,
  Saint-Barthélemy, Martinique, French Guiana, Réunion, Mayotte and Saint Pierre and Miquelon next to RAF20, each to
  the datum of the RGE ALTI's altitudes there: the IGN relief, the 3D Tiles and point clouds in altitudes and
  `map.geoidHeight` lifted onto the ellipsoid there too (-40 m in the Antilles, +3 to +7 m in Réunion), within 0.1 m
  of the full grids. Their coverage and accuracy in the guide's
  [French geoid](https://ideal-adventure-zqn6y6p.pages.github.io/guide/basemaps#the-french-geoid); `bun
scripts/geoid.ts` makes the grids again from PROJ's data, each node stored as its difference from its neighbours
  (all the grids in 11 KB gzipped, RAF20's alone took 14 KB: the engine no bigger). A relief tile out of reach of
  every grid skips the geoid.
- GeoArrow tables in the feature layers (#502): `addFills`, `addLines` and `addCircles` (and their `setData`) take an
  Arrow table with a GeoArrow geometry column (`geoarrow.point`, `.linestring`, `.polygon`, their multis, `.wkb`; or
  a GeoParquet file's primary column) as well as GeoJSON, read from its buffers without apache-arrow (about 4 KB
  gzipped, against 51 KB for apache-arrow's reader). Its CRS is read into Mercator; its other columns are the features'
  properties, for the styles, the filter, picking and the export. A million fills: a third of their GeoJSON's
  JavaScript heap, the page's part of adding them in half the time.
- `toGeoJson()` on the lines, circles, fills and volumes: their features as a FeatureCollection, made from a table's
  columns (`featureAt` and `features` too).
- The engine built natively (#500): `cargo build -p isard-wgpu` on a desktop or a server, drawing through Vulkan,
  Metal or DirectX 12. What it asks of its host is behind ports (`host`: the clock and its tasks, the raster tiles'
  requests and their abort, the image decoder, the application's loaders, the images copied into textures, the
  surface), the browser's as before and a native one; `Engine::headless` draws into a texture read back
  (`read_frame`). Not built natively yet: the layers the page's workers load (3D Tiles, models, point clouds), the
  custom layers, the immersive sessions. A test draws a frame headless and compares it as the visual tests do
  (lavapipe's software Vulkan in the checks).
- Every WGSL module of the engine made in one place (`render::shaders`) and validated by naga in the tests, as WebGPU
  takes it and translated to GLSL ES 3.0 as the WebGL2 fallback does, without a GPU.
- A frame's draw list in the core's types (#501): `isard_core::draw`, what a layer draws (draws of a specialised
  material, their mesh and bindings by handle, their ranges, the passes it takes part in: the frame, the scenes'
  depths, the lights, picking), and `draw::graph`, the frame's passes and what each reads and writes. The extrusions
  are drawn through it, encoded by the engine's backend (`render::draw`) rather than by the layer, their pictures
  the same on both renderers and natively; a native test draws blocks in the sun and picks one.
- A native application, `isard-native` (`apps/native`, #528): the map drawn by the engine in a window on Metal
  (Vulkan, DirectX 12 elsewhere) through wgpu, without a browser or WebGPU. The IGN's relief and orthophotos (or PLAN
  IGN) from the Géoplateforme, OpenFreeMap's buildings raised in 3D in the sun with their shadows, the places named,
  navigated with the mouse and the trackpad as in a browser (the engine's own `pan`, `zoomAt`, `rotate`). Its
  requests and decoding run in-process through the engine's native host ports, its vector tiles read and cut on
  threads by the core (`isard_core::data::mvt`, `cartography::vector_tiles::cut`, fuzzed by the `mvt` target), its
  labels' glyphs read and their names shaped by it too (`cartography::glyphs`, `symbols::text_style`,
  `vector_tiles::tiles_around`): an application is a host, its computations the core's (docs/contribute/domain.md,
  rule 2; `apps/` checked by the crates' layout). One clip of rings to a box in the core (`mesh::shapes::clip_to_box`),
  the rasters' masks' and the vector tiles' cut. `cargo run --release -p isard-native`; `--profile` measures its frames on `bun run profile`'s
  moves, `--screenshot` draws it headless to a PNG. The native host's `Decoder` answers later (on the application's
  threads), `Engine::windowed` opens a window's surface. What is not native yet (#516) in its README.
- `isard-scene` (`crates/scene`, #529): the scene without a GPU, the layers' state and what they prepare each frame,
  drawn by any backend. The extrusion layer, its overlay (anchor, page tables) and its feature tables moved there from
  `isard-wgpu`, which keeps their page API and draws them from their list; a draw's groups described in the core
  (`draw::Group`, `Bindings`, `Resources`). The lint keeps the scene free of the GPU and `isard-metal` free of wgpu.
  The vector tiles' layer joined it (its tiles, sublayers, slots, draw list, the picking of its fills), and the
  ground's draws of a frame (`ground`: the tiles of a raster stack or of the relief alone, their instances, uniforms
  and groups described); `isard-wgpu` wraps both with its own passes. The circle, line, fill and volume layers
  too (`data::circles`, `data::lines`, `data::fills`, `city::volumes`) the network (`networks::network`), the flows (`weather::flow`) and the labels
  (`cartography::symbols`, their glyph and icon atlases images of the GPU's memory: `Gpu::atlas`), `isard-wgpu` keeping their page API and its own passes (the lines'
  pieces sorted by their parts over the relief, the fills' pixel features, the network's heat map).
- `isard-metal` (`crates/renderers/metal`, #529), the second renderer being built: Metal without wgpu. So far every WGSL module
  translated to MSL by naga, each resource given its slot, and compiled by the system's Metal device in its tests;
  the GPU's memory port on Metal (buffers, uniforms and tables by handle), checked by reading them back; the blocks
  drawn from the scene's extrusion layer and its draw list (`draw::Renderer`), compared with wgpu's picture of the same
  scene (the native test `blocks_alone`): every pixel alike, its shaders compiled as wgpu compiles them (their positions
  invariant). A material's interface in the
  core (`draw::material`: its vertices, its steps per pass), both renderers' pipelines made from it. Then a vector
  style's tiles (`vector_blocks_alone`: fills, solid and translucent blocks) and the ground (`raster_alone`: a raster
  layer over Web Mercator's plane, its pool a texture array of the port, `Gpu::array`), both 0 pixels apart from
  wgpu's pictures; the vector tiles' and the ground's materials (`Tile…`, `Ground`) described in the core. Then the
  circle, line and fill layers (`feature_lines`, `circles`, `feature_fills`, `fills_over_relief`: a shadow volume over
  the relief, `feature_volumes`, `network`, `network_over_relief`, `flow`, `symbols`, `models`), 0 pixels apart. The models load natively too
  (a glTF / GLB fetched through the application's network, decoded in the thread, its images by the application's
  decoder): `addModels` in the native app. The picking on Metal too (`Renderer::pick`:
  the same answers as wgpu's at a grid of points, flat and over the relief), and the features' ids the effects read (the
  frame's graph's `ids` node, `effect_ids`). The 3D Tiles' meshes and points drawn from the scene
  (`isard_scene::city::tiles3d`: the finest tiles, then their stand-ins by level, `Stencil::Level` with a reference a
  draw; their materials `Material::Tiles3d` and `Material::TilePoints`). The
  3D Tiles natively too: a tileset fetched through the application's network, its tiles decoded here and their images
  by the application's decoder, `addTiles3d` in the native app; a
  tileset drawn by Metal from the same scene's draws (`tiles3d`), 0 pixels apart from wgpu's. The splats too: their
  sort on the GPU and their projection described in the core (`draw::compute`: the kernels and their dispatches), the
  scene's (`isard_scene::city::splats`: a tile's splats, sorted again when the view turns, projected each frame, their
  quads in the frame's draw list, `Material::Splats`, or, hidden by the scene's depth, drawn off the frame then laid
  over it, `Material::SplatsAlone` and `Material::SplatsCompose`, the scene keeping their target), run by Metal's
  compute and by wgpu's (WebGPU and natively: wgpu's own sort and its own pass off the frame retired; the WebGL2
  fallback keeps its sort on the CPU); `tiles3d_splats` 0 pixels apart, the splats examples as before. The
  scenes both renderers' tests draw written once, in
  `isard-test-scenes` (`crates/renderers/scenes`): their data and how two pictures are compared.
- The point clouds natively and on Metal (#529). Natively as in the browser: a COPC, EPT or Potree cloud read through the
  application's network (its head, hierarchy pages and nodes by range requests; a node asked again after a 429 as the
  workers do), its nodes decoded by decoding threads standing for the workers with their code (`lidar::decode`), its
  CRS the application's (`PointCloudCrs`): `add_point_cloud`, `point_cloud_stats`, `point_cloud_info` and
  `point_cloud_point` in the native API. Their points and their Eye-Dome Lighting drawn from the scene
  (`isard_scene::lidar::points`: `Material::Points`, `Material::Edl`, the layer's targets off the frame,
  `Pass::Offscreen`), by wgpu and Metal alike; the clipping volume described in the core (`isard_core::analysis::clip`)
  and applied by Metal too. Metal draws a COPC cloud, with and without EDL, whole and cut by a box, 0 pixels apart from
  wgpu (`copc`, `copc_edl`, `copc_clipped`, `copc_edl_clipped`); the point cloud examples as before, cut by a box too.
- Each crate played on its own from the command line, without the map nor a GPU, for whoever discovers one:
  `isard inspect <file>` reads a file with the crate that owns its format, found by its first bytes, and says what it
  understands, naming the function that read each part (LAS, LAZ and COPC by `isard-lidar`: header, CRS, octree,
  points decoded; GRIB2 and NetCDF by `isard-weather`: each grid; glb, b3dm, i3dm, pnts and cmpt by `isard-tiles3d`:
  meshes, points, images, features); `isard tiles` shows the tiles `isard-core`'s camera chooses, on the plane or the
  globe; `isard draws` prepares a few buildings and circles with `isard-scene` and prints their draw lists and the
  frame's passes, the renderer's contract as text
  ([crates/tools](https://github.com/IGNF/isard/tree/main/crates/tools)). The tool computes nothing of its own: the
  ground's tiles by `isard_scene::ground::select` (the scene's own every frame), a grid's date by
  `isard_weather::time::civil` (the inverse of `time::millis`), a LAZ file told by `isard_lidar::las::Header::compressed`.

### Changed

- The KTX2 module (`isard_basis`, loaded with the first KTX2 image) from 603 to 412 KB gzip: its transcoder
  (`basisu`, vendored) trimmed to what glTF's KTX2 holds and isard reads, its HDR and XUASTC sources and its PVRTC,
  ATC and FXT1 targets behind features left off.
- What the map measures by drawing (`map.surfaceAt`, `map.lineOfSight`, the relief under an observer, the camera's
  floor without relief, the first surface on its arm, the highest round its eye) is the engine's
  (`isard_engine::probe`), the backend drawing only the probe it asks for: the native app on Metal keeps the camera
  out of the buildings as wgpu does. Metal's reads no longer wait for the GPU (taken once the commands that copied them
  are done), and its frames are timed on the GPU: `isard-native --backend metal --profile` prints its GPU column.
- The camera's depth copied for what is under a screen point (`map.pickSurface`, the camera's pivot and grab) is the
  scene's (`isard_scene::depth_copy`), a material of the core (`Material::DepthCopy`) drawn from the frame's graph by
  any backend: the native app on Metal pivots on and grabs the buildings as through wgpu. wgpu's own pipeline for it is
  gone; `bun run port <example> --eval='<expression>'` prints a value of the page once loaded (`map`: its map).
- Shader layers (`map.addShaderLayer`) drawn from the core's materials described at run time
  (`isard_core::draw::custom`) by the scene's layer (`isard_scene::custom::CustomLayer`), as an application in Rust
  draws its own WGSL natively, through wgpu or Metal (`Engine::add_wgsl_layer`, `wgsl_layer_mut`): the same uniforms
  by name, textures (the page's twelve formats, sampled with `isard_linear` or `isard_nearest`), attributes given one by
  one, counts, picking and shadows, the same picture; wgpu's own pipelines for them gone. A new attribute or texture
  makes the layer's material again, the pipelines of the one before freed once no layer holds it.
- The layers' depth off the frame (a point cloud's lit points, the splats hidden by the scene's depth) no longer kept
  after their pass, by wgpu and Metal: tested in the pass alone, what a later pass reads packed in their colors.
- A point cloud cut in files (`files`: LiDAR HD's, a VPC's, the page's own) followed by the engine, in the browser and
  natively alike (`isard_lidar::files`: the files over the view asked each time the camera stops, the nearest the
  center kept, those open first; a VPC read once; LiDAR HD's tiles read from their vector tiles by the decoding
  workers). Natively `follow_point_cloud_files(id, FilesSource, (min_zoom, max_files))` and `point_cloud_files`.
  `vpcFiles` and `lidarHdFiles` are now sources the engine reads (`{ vpc }`, `{ lidarHd: true }`), the page's
  `followFiles` gone. URLs against their document's in `isard_core::data::url`, the 3D Tiles' and the VPCs'.
- A point cloud's style natively typed (`PointCloudStyle`: `isard_lidar::stream::Style`, its classes over the defaults,
  its ramp), as the page's; the default classes and ramp in the engine (`isard_lidar::style::CLASSIFICATIONS`,
  `ELEVATION_RAMP`, the page's tables checked against them), drawn before a style is set, in place of grey.
- A point cloud's CRS read by the engine from its file, in the browser and natively alike (`isard_geodesy::wkt`: its WKT,
  a Potree's proj4 definition, an EPT's EPSG name; the geoid by default for Lambert-93, the CC zones and a WKT naming
  IGN69 or NGF), in place of the page's TypeScript (`wktCrs`, `pointCloudCrs`, gone). The page gives the CRS a file's
  code names (`crs`, registered or built in by its geodesy module); natively the CRS built in is the engine's
  (`crates/geodesy`), the application's own only when it is not (`add_point_cloud(urls, (resolve, crs))`: its inverse,
  and `PointCloudCrs`, the geoid and the vertical scale and offset over what the file says).
- Draco geometry and KTX2 (Basis Universal) images decoded by isard's own modules, a single decoder in the browser and
  natively: `isard_draco_bg.wasm` (`draco-core`) and `isard_basis_bg.wasm` (`basisu`, the reference transcoder
  ported), served with the package and loaded by the decoding workers with the first tile that needs one, in place of
  Google's Draco decoder (gstatic.com) and three.js's Basis transcoder (jsDelivr). No third-party request nor
  `'unsafe-eval'` any more for them; the `decoders` option (`DecoderUrls`) and `isard-assets`' `decoders` part are
  gone. The same tiles drawn as before (a Draco tile and a KTX2 tile 0 pixels apart on WebGPU and WebGL2). The KTX2
  module is larger than three.js's transcoder (604 KB gzipped against about 220): trimmed next to glTF's sources.
- Natively, the 3D Tiles and models decoded as in the browser's workers: Draco geometry, the splats' SPZ streams, the
  instanced, composite and SOG tiles (`isard_tiles3d::decode::decode_here`).
- Natively, the 3D Tiles as in the browser: their KTX2 images transcoded to the best format the GPU reads, their
  opaque images compressed in BC1 or ETC1 (`isard_scene::city::images`, the same for every backend: images given
  whole through the GPU's port, `Gpu::compressed`, `BlockFormat`), their features colored by the application's function
  and their properties read (`set_tiles3d_feature_colors`, `tiles3d_feature`, `tiles3d_find`, `tiles3d_stats`), the
  decoded tiles kept on the CPU within `tilesCache`. Metal draws a KTX2 tileset and an instanced tileset of colored
  features 0 pixels apart from wgpu (`tiles3d_ktx2`, `tiles3d_features`).

- The renderers side by side in `crates/renderers/` (#529): `crates/engine-wgpu` is now `crates/renderers/wgpu`,
  `crates/metal` `crates/renderers/metal` (their crates' names kept: `isard-wgpu`, `isard-metal`); an open branch
  touching them rebases onto the new paths. `isard-scene` also depends on `isard-weather` (the flows) and
  `isard-tiles3d` (the models' meshes), which `isard-wgpu` already held: the engine's modules carry no new code.

- A branch measured against main in one command (`bun run perf:main [examples] [--runs=2] [--profile]
[--renderer=webgl2]`, `scripts/perf/against-main.ts`): main built apart in a cached worktree (`$TMPDIR/isard-perf`,
  built again only when main moved), `bun run perf` (and `profile --parts`) run on both sides alternately, under the
  machine's measuring lock, refused while a build or another measure runs and, unless `--force`, while a game runs or
  the load is high. A before/after table of the medians with a verdict per number (within noise, better, WORSE), a
  one-line conclusion and a report with the Markdown table for the PR.
- The visual tests on Playwright Test (`playwright.config.ts`, `scripts/visual/visual.playwright.ts`): a test per
  example, view and version, the same Chrome, fixtures, wait and comparison (pixelmatch, at most 0.5 % of pixels), the
  same pictures. A failure's baseline, picture and difference are attached to an HTML report
  (`bunx playwright show-report tests/visual/report`) that shows them side by side or under a slider; in the checks the
  five runners' reports are merged into one (`visual-report` in the run's artifacts). `bun run test:visual` keeps its
  flags; the baselines are written only with `--update` or `--record`.
- The scripts grouped by what they are for, each folder with a README (`scripts/README.md`): `build/`, `test/`,
  `lint/`, `perf/`, `docs/`, `release/`, `dev/`, `shared/`. The `bun run` names are unchanged; a script run by its path
  takes its folder (`bun scripts/build/sbom.ts`, `bun scripts/lint/inline-tests.ts`, `bun scripts/dev/viewer.ts`).
- The scripts made readable (`scripts/`): the visual tests cut by role (`scripts/visual/`: the cases, the recorded
  network, the drawing, the comparison), several examples drawn at once (`bun run test:visual --jobs=N`, 3 by default
  locally, 1 in CI) and a summary at the end (the failures and their reasons, their pictures in `tests/visual/out/`,
  the command to rewrite their baselines, the warnings that do not fail). The arguments, the local server, Chrome's flags and the numbers printed shared in
  `scripts/shared/` and `scripts/chrome.ts` instead of copied in ten scripts; `perf`, `profile` and `port` cut into
  named steps, their header showing a line of output and what each number means, `port` ending on a summary;
  `check` ending on a line per step and the commands to rerun the failed ones; `size` saying how much of each budget
  is used; `build` listing its WebAssembly modules in one table, each named as it builds (its output byte for byte
  the same). Flags, exit codes, budgets and thresholds unchanged.

- What the layers keep on the GPU through a port of the core (`isard_core::draw::gpu`, #529): buffers and tables by
  owned handles, made and written from the bytes the layers already have, freed by the backend at the next frame once
  given back, their groups made and kept by the backend (`render::draw::memory`). The feature tables of the lines,
  circles, fills, volumes, vector tiles and extrusions, the extrusions' meshes, uniforms and anchors, and a network's
  node values are on it: the extrusion layer holds no GPU object but its overlay. The first step of a second renderer
  on the same draw lists; the pictures unchanged on both renderers and natively.
- The point clouds' LAZ decoder on laz 0.14: a COPC chunk decoded 1.4 to 3 times as fast (native), the point cloud
  module some 1.5 KB gzipped larger.
- `CHANGELOG.md` merged by its entries (`scripts/changelog-merge.ts`, set up by `bun run setup:git`): each branch
  adds to `[Unreleased]`, and the second to merge no longer conflicts; git keeps one side's entries and adds the
  other's in their section (Added, Changed, Fixed), an entry rewritten on one side replacing the old one, anything
  else left to its own text merge.

- The SDK's sources and tests cut by trade (#526): `packages/typescript/src/` and `test/` hold a folder per trade
  (geodesy, data, networks, relief, weather, lidar, city, cartography, imagery, defense, analysis) beside a base every
  trade uses (`map/`, `layers/`, `style/`, `ui/`, `react/`, `bind/`, `workers/`, `decoding/`, `util/`; `cli/`, the
  `isard-assets` command, which gathers every trade's files; `wasm/`, the bindings the build generates), in place of
  `basemap/`, `data/`, `layers/` and `map/` by technical role. `workers/` keeps the workers' entry points, each job of
  the basemap workers in its trade's `worker/` folder (the labels and images in cartography's, the trees, lamps and
  furniture in the city's, the streets' wind in the weather's), what they share in `decoding/basemap/` (their
  messages, their state, a tile's geometry, the points along lines). The tests' helpers and fixtures in the folder of
  the trade that uses them, `test/shared/` keeping those several use (the engine's fakes, the map's harness, the MVT
  writer). The dependencies between trades are declared in `scripts/trades.json` and checked by `bun run lint`
  (`scripts/trades.ts`: no undeclared import, no cycle, every folder a trade or the base, no shared test file used by
  one folder only, the table of `docs/contribute/domain.md` made from it). The rules the repository is cut by, and
  why, in that page. The package's entry points and API are unchanged; the other files of `dist/` follow the sources'
  folders (`dist/geodesy.js` is `dist/geodesy/module.js`, `grids.js` and `grid-module.js` are in `dist/weather/`,
  `panoramax.js` in `dist/imagery/`), none of them an entry point.
- The Rust crates by layer, their folders by trade (#526): `isard-core` keeps the base every trade uses at its top
  level (the camera and its views, the tiles in view and their loading, the raster tiles' pool and its page tables,
  the draw list, picking, the shared geometry and styles) and a folder per trade: `cartography/` (the vector tiles,
  the labels, a raster in a projected CRS's own grid), `relief/` (the altitudes cleaned and raised to the ellipsoid),
  `city/` (extruded buildings and their roofs, models), `networks/`, `analysis/` and `imagery/` (panoramas,
  projectors). The crates loaded apart are named as their trades, `crates/lidar` (`isard-lidar`, was `pointcloud`)
  and `crates/weather` (`isard-weather`, was `grid`, with the flow layers' particles from the core); their modules keep
  their names (`isard_points_bg.wasm`, `isard_grid_bg.wasm`: an application's URLs). The command line is
  `crates/tools` (`isard-tools`, `bun run test:tools`), its command still `isard`, with `isard splat-tiles` (was a
  binary of `isard-tiles3d` behind its `cli` feature; `bun run splats:tiles` unchanged). Every crate in Cargo's
  layout: unit tests beside their module, the acceptance tests against PROJ through the public API in `tests/`, each
  crate's data in `data/`. `bun run lint` checks the layout (`scripts/crate-layout.ts`), the trades' dependencies in
  the core's folders and between the crates (`scripts/trades.ts`), and that the crates' paths the docs cite exist
  (`scripts/doc-paths.ts`). The WebAssembly modules and the workers' bundles keep their sizes (`isard_grid_bg.wasm` 69.9
  KB gzipped with the particles in its crate; `basemap.worker.js` 36.1 KB, its jobs imported in their former order: the
  bundle lays its modules out as they are imported); the package's own modules 1.0 KB larger gzipped (413.9 KB of a
  423.5 KB budget), their imports' paths longer across the trades' folders. Measured against main, alternating, twice:
  the benchmarks within ±2 % either way (tiles::select tilted z15 43.7/43.3 µs before, 42.9/43.0 after; pieces/build
  200k 8.43/8.49 ms, 8.43/8.47), the main thread's frame the same (vector-3d 2.1/2.3 ms, 2.2/2.3; vector-night 3.7/3.8,
  3.7/3.6), the GPU's parts the same, the first frame 36/38 ms before, 36/36 after (basic), 47/47 and 48/47 (lambert93,
  `isard/geoplateforme`).
- The vector tiles' buildings drawn through the frame's draw list (#501): a draw per raised sublayer and tile in view,
  of the blocks' material (`Material::Blocks`, now telling an extrusion layer's blocks from a vector style's, a
  pipeline each), the tiles kept by handle, their depth, lights and ids following from the material's passes; the
  layer encodes the part of its list of one sublayer at a time, between its fills and lines. The blocks' pipelines
  made in one place for both (`render/draw/blocks.rs`): the engine 5 KB smaller gzipped. Pictures and frame times as
  before; a native test draws a vector style's blocks in the sun and at night and picks one.
- The projections written twice, in Rust for the flat views and in TypeScript for the data (Lambert-93, the CC zones,
  the UTM zones and overseas grids, the polar stereographic grids), are tested on one file of reference points made
  with PROJ (#497): `tests/fixtures/crs.json`, written by `isard proj-check --write`, read by `cargo test` and
  `bun test` (forward and back within a millimetre, the meridians' convergence within 1e-6°). Both already agreed
  with PROJ: to 0.1 mm, the convergence to 2e-8°.
- The size budget of the package's modules counts those in `dist`'s folders too (`map`, `basemap`, `data`, `layers`,
  `react`, `ui`…), not the top level's alone (#510): 184 modules, 403.3 KB gzipped where 14 made 50.9 KB, the budget
  set again at 423.5 KB; the build prints their size folder by folder. The six bindings in `dist/wasm` no budget
  counted (the WebGL2 fallback's, the grid, 3D Tiles, SOG, Potree and tessellation modules') have theirs, `other
bindings`: 53.3 KB gzipped, 35.9 of it the fallback's, the budget 56 KB.
- The crates' unit tests inline again, as Rust has them: at the end of the module they test, in
  `#[cfg(test)] mod tests { … }`, no longer in `<module>/tests.rs` (78 folders held nothing else). `bun run lint` fails on a test module in a
  file of its own under `src/`, which `bun scripts/inline-tests.ts` moves back; the integration and acceptance tests
  stay in each crate's `tests/`. A trade of the core that is one module is its file for `scripts/trades.ts`
  (`networks.rs`, `relief.rs`), no longer a folder. Nothing changes for the packages.
- The lines, circles and fills keep a table in columns (`FeatureColumns`, GeoArrow's layout, the positions in Mercator
  in 64-bit floats) and GeoJSON as it is given, its geometry made in the same layout for the engine; the engine's
  arrays, the styles, picking and the export come from either. A style without a function nor an expression is
  evaluated once for all the features. `FeatureLayer` takes the type of its data and of its rows
  (`FeatureLayer<P, S, D, R>`); `bun run perf features` measures a million features pushed as GeoJSON and as a
  GeoArrow table.
- The domain computations in one crate, `isard-geodesy` (`crates/geodesy`, #499), one implementation for the whole of
  isard: the bodies' ellipsoids and their ECEF and east-north-up frames, the French geoid, the projections forward and
  inverse on any ellipsoid (Krüger's series to the sixth order, the latitude back by Newton's steps) with their
  meridians' convergence and scale factor, attitudes turned to true north, moved out of `isard-core` (`body`, the
  projections of `view::camera`). The engine runs them, the command line too, and the SDK's built-in CRSs are a facade
  over their WebAssembly module (`isard_geodesy_bg.wasm`, 20 KB gzipped, embedded in the package and compiled the
  first time a CRS needs it, a map without one never paying for it: `getCrs`, `reproject` and `gridNorth` stay
  synchronous); the TypeScript formulas are gone. Arrays of points
  cross in one call: `reproject`, the feature layers' GeoJSON in another CRS (read as given, made Mercator straight into
  the engine's arrays, with no reprojected copy of the features kept), GeoArrow tables, point clouds, vector tiles and
  rasters of another grid, a part at a time (the module's memory, which never shrinks, kept at 512 KB for them).
  Faster than the TypeScript was: `reproject` of a million positions in Lambert-93 in 127 ms (603 before), in UTM in
  163 ms (684); a point's inverse 161 ns (504), a UTM point's forward 103 ns (204); a Lambert-93 point's forward alone
  slower, 50 ns (31: the call into the module), the few callers of a point at a time in a loop (the grids' samples)
  given `forwardMany` instead. The transverse series summed by Clenshaw's recurrence, without WebAssembly's libm
  `hypot`. A million GeoArrow lines in Lambert-93 added in 877 ms (1780), as GeoJSON 874 ms (1950). Within a micrometre of PROJ (0.1 mm before, in Rust and TypeScript). `tests/fixtures/crs.json`
  is written by `isard proj-check --write` (`scripts/crs-fixture.ts` removed), each point with its place and PROJ's scale
  factor. The WebGPU engine 0.7 KB larger gzipped (the projections on any ellipsoid), the package's modules 2 KB smaller.
- The geoid's grids described by a manifest, `crates/geodesy/data/geoid/grids.json` (territory, PROJ grid, datum,
  layer, geometry), read when the crate is built: a grid added or replaced without code, `bun scripts/geoid.ts` writing
  its file and its entry; its reference points against PROJ in `tests/fixtures/geoid.json`, compared by
  `isard proj-check`. "Changing the geodesy" in the docs says how, for a geodesist who never touched the engine.
- `bun run lint` checks the dependency rule (`scripts/dependency-rule.ts`): the pure crates reach neither wgpu, naga,
  web-sys, js-sys nor wasm-bindgen, but behind the features that build their WebAssembly module.
- The WGSL modules, the view's uniforms and a layer's anchor in the core (`isard_core::draw::shaders`, `draw::view`,
  `draw::overlay`, #529): one source
  for every renderer, the `.wgsl` files under `crates/core/src/draw/shaders/`; the engine makes them as before, its
  tests validating each with naga for WebGPU and the WebGL2 fallback. The modules' code unchanged.
- The layers over the ground's group (`Overlay`: lines, circles, volumes, extrusions, networks, flows, symbols,
  vector tiles, models) and the page tables of the 3D Tiles' drapes on the GPU's memory port (#529): their uniforms a
  port buffer, their page tables port grids (`Gpu::grid`, `Rgba8Uint`), the relief and a draped raster read through
  the core's `draw::overlay::TilePool` and their pools bound by handle (`draw::gpu::Pool`). Pictures and frames as
  main's.
- Natively, an application's network answers range requests (`host::native::Network::get` takes a byte range: 206 with
  those bytes, or the whole file when it is no longer), as a point cloud's files are read.

### Fixed

- Buildings cut by the clipping volume with a section color, in the browser and natively: their walls and roofs no
  longer turn the section's color where the cut does not reach them, and the faces the cut opens are filled. Each
  block's triangles are now turned out by its face's normal (`city::extrusion`), whichever way its polygon's rings
  turn and however earcut or a sloped roof orders them: the section shows the insides alone.
- The clipping volume cuts the 3D Tiles again (`setClipVolume`, as the docs say): since their meshes and points were
  drawn from the scene (#554, on main after 2.37.0, in no version), their pipelines no longer read it. A native test
  cuts a tile (`tiles3d_clipped`).
- The development tools past their open advisories: ajv at 8.18.0 (ReDoS with `$data`), and in `isard-map`'s lock
  Tornado at 6.6.1 (open redirect) and Soup Sieve at 4.1 (three denials of service); the lock resolves for Python
  3.11.5 or later, which Soup Sieve 4 needs, the package itself still installing on any 3.11.
- A vehicle's panoramas whose attitudes are given in another projected CRS than Lambert-93 (the CC zones, UTM
  overseas) are turned by its meridian convergence there too (`gridNorth`), no longer by none (#496).
- `gridNorth` gives PROJ's meridians' convergence within 1e-6° (a step of the grid either side, its longitudes in metres
  of the ellipsoid's parallel): it was 0.3 % short of it in Lambert-93 (0.0014° at Paris), up to 0.0025° on the polar
  grids; tested on `tests/fixtures/crs.json` (#499).

## [2.37.0] - 2026-11-18

With `isard-react-native` and `isard-map` (Python) 2.37.0.

### Added

- The Sandbox's bricks: what isard does (basemaps, relief, layers, analyses, controls, camera), dragged into the code
  where it is dropped or added with a click, the map run again, its imports added; into a description shown in JSON,
  its place in it. Most are read from the examples' code (`// #region brick: …`), so they follow the examples. The
  examples' JSON files are edited and run in the Sandbox too (_A map in JSON_ there failed to load its description).
- The example _A map in JSON_ (`map-description`), in its five versions: the whole map in one JSON file, made by
  `GeoMap.create`, brought to another description by `setSpec`, given back by `toSpec`. The docs' rasters and lines
  pages show each layer as a description too. `MapDescription` takes `$schema` (the schema an editor checks it with);
  `toSpec` gives the camera to the centimetre.
- A map described in one object (#478): `GeoMap.create`'s `layers`, added once the map is made, in order, each as
  `map.add` takes it (`{ type: 'raster', url }`…), and `controls`, each by its type and the options of its class
  (`{ type: 'navigation', position: 'top-right' }`, `'scale'`, `'search'`, `'coordinates'`, `'minimap'`, `'time'`,
  `'attribution'`); `controlOf` makes a control from its description. The guide's page
  [A map in one object](https://ideal-adventure-zqn6y6p.pages.github.io/guide/map-description).
- A map's description as JSON (#478): the feature layers' styles and `filter` take MapLibre expressions of their
  features' properties as well as functions (`color: ["get", "color"]`); `map.load(spec)` adds a layer once what it
  reads is there, a feature layer's `data` as a GeoJSON file's URL and the layers read from a file or a server
  (`'pmtiles'`, `'mbtiles'`, `'geopackage'`, `'nitf'`, `'photo'`), as `GeoMap.create`'s `layers` do (their files
  downloaded at once, the layers added in their order); `'splats'` in `map.add`; the description's JSON Schema in the
  package (`isard/map.schema.json`) and on the site.
- A map saved and opened again (#478): `map.toSpec()` gives its description back (the scene and the controls as given,
  the camera as it stands, the layers added from a description still on the map), `GeoMap.create` makes it again;
  `map.setSpec(description)` brings it to another one, only what changed applied (the scene's setters, the camera, the
  controls changed; each layer, found by its `id` or its place, kept, restyled, given its new data or made anew, the
  others removed, the new added, in order). `isard/bind`'s `layerChange` takes the comparison of values.

### Changed

- The engine's core crate `isard-geo` (`crates/geo`) renamed `isard-core` (`crates/core`, `isard_core::` in Rust): the
  camera, the tiles in view, the bodies and the geoid, the meshes, the labels, picking, the analyses; no GPU, no I/O,
  tested natively. The name no longer reads as the `geo` crate of the Rust ecosystem's GeoRust. Nothing changes for
  the npm and Python packages.

### Fixed

- A map's description downloads a GeoJSON file read by several of its layers once (`GeoMap.create`'s `layers`,
  `setSpec`): the example _A map in JSON_ downloaded its 2 MB of communes twice, for the fills and the outlines.
- `map.setViewshed` given an observer without a `position` as `[longitude, latitude]` (a bare position, `{ lng, lat }`,
  a misnamed option, a click's `lonLat` off the Earth) throws a message saying what it expects, the viewshed left as it
  was, in place of a `TypeError` from inside the map (`observers is not iterable`, `reading '0'`) or an observer put at
  0° 0°; its documentation says that on a map without relief nor buildings the whole range is seen.

## [2.36.0] - 2026-11-17

With `isard-react-native` and `isard-map` (Python) 2.36.0.

### Added

- `addRaster`'s `blankTiles`: the images a server answers for a tile without data (byte length and FNV-1a of the
  bytes), counted as no tile, the coarser tile standing in; `geoplateformeWmts` sets the Géoplateforme's.
- A vector style drawn as geometry (`vectors()`) over the relief at the `'medium'` and `'low'` qualities: its fills
  and lines drawn into raster tiles draped on the ground (`raster()`'s, 512 pixels, 256 at `'low'`), its buildings
  and circles as geometry, the tiles cut without the fills' and lines' features meanwhile; switched as the quality or
  the relief change. Over the Alps tilted 68°, 6 to 7 ms of GPU a frame and 60 frames a second, against 12 to 13 as
  geometry at `'medium'` (28 at `'high'`, unchanged); for a pool of textures of 97 MB (64 at `'low'`), the lines as
  wide as their tile's level draws them, the fills and lines no longer picked.
- The 3D Tiles' tiles kept on the CPU as their workers decoded them (#448), within a budget of their own
  (`tilesCache`, megabytes; `'auto'`: 64 on a touch screen, 256 elsewhere; 0 keeps none): a tile unloaded from the GPU
  past the map's `memory` and seen again is only uploaded, neither downloaded nor decoded again, as 3DTilesRendererJS
  does with its `LRUCache`. Over the Lille photomesh, a view seen again after six others (the GPU budget at its least)
  is complete in 56 ms in place of 160 to 210. A layer's `stats()` gives `cachedMb`.
- An immersive session drawn through WebGPU where the browser binds WebXR to it (#185, `XRGPUBinding`, behind a flag
  in Chrome for now): a projection layer of the map's own device, each eye into its layer of the layer's texture
  (`renderXrTexture`, the session's projections turned to OpenGL's depth), the controllers' rays and their picking as
  on the WebGL2 fallback. A WebGPU map asks its adapter fit for immersive sessions (`xrCompatible`) in such a browser
  only, as usual where none can be. Elsewhere a session still draws through the WebGL2 fallback.
- An immersive session's controller picks what its ray points at (#185): `onSelect` gives the `feature` nearest along
  it (a building, a road, a fill, a 3D tile), a frame or two later, the picking drawn along the ray (`requestPickXr`);
  a façade with no ground under the ray too, `lonLat` then undefined.
- In an immersive AR session, the map laid on a real surface (#185): where the device finds surfaces (WebXR's
  hit-test), it follows the one it looks at (a table, the floor), its center on it, until a tap or a trigger lays it
  there; `surface: false` keeps it at its `lift` in front of you, as where the device finds none.
- The controllers of an immersive session (#185): each one's ray drawn to where it meets the map's ground. Its trigger
  there takes you to that point (`teleport`, in VR by default) and calls `onSelect` with its `lonLat`; its grip drags
  the map, up and down too, and both grips scale it and turn it round the point between the hands.
  `session.getPlacement()` says where the map stands after these moves.

### Changed

- The WebGL2 fallback's module 63 KB lighter (gzipped, 1725 → 1661 KB): built without wgpu's WebGPU backend, which it
  never uses (the engine's `webgpu` feature, on by default; the fallback built `--no-default-features --features
webgl`).

### Fixed

- On the globe seen from close and pitched (around zoom 5 to 6), a wedge of the ground along the bottom edge of the
  screen left without tiles, the globe's color showing through: a coarse tile was culled when all its samples lay past
  the frustum's bottom plane while the sphere bulged into view between them; its samples are now tested raised by
  that bulge too.
- The Géoplateforme's orthophotos and Plan IGN white past the edge of their data inside their extent (the Swiss side
  of the Jura at level 13 and over, seen from the globe example): its white images, answered 200 rather than 404, are
  now no tile, the coarser imagery standing in.
- A vector style's lines over the relief (`vectors()`, #424) drawn with the vertices of eight parts each, every one
  of them working its piece out again (some ten reads of the relief), though most pieces lie on ground smooth enough
  for one. Through WebGPU a tile's pieces are now sorted by the parts the relief asks of them (a pass telling each
  piece's, read back as the relief under the tile changes), each sublayer's buckets of 1, 2, 4 and 8 parts drawn with
  their own vertices alone. `globe-ign`'s lines (PLAN IGN over Paris) take 2.8 to 3.2 ms of GPU a frame in place of
  7.3 to 7.5 on an M5, its frame 9.4 to 13.4 ms in place of 15 to 22; the same image. The WebGL2 fallback, whose
  reading back holds its main thread, draws them as before.
- The GeoJSON lines over the relief (`addLines`, #424) drawn the same way: through WebGPU their pieces sorted by
  their parts, each bucket's squares in order (a counting sort from where they lie, in their own buffer), sorted
  again once the relief under them has settled for ten frames rather than at each of its generations as tiles come.
  A million pieces over the Alps take 17 ms of GPU a frame in place of 29 to 32 on an M5, panned at 60 frames a second
  in place of 35 to 37, the 95th percentile of the main thread unchanged (5 to 6 ms); the same image.
- The labels' placement while the map moves held the frame it fell in: worked out at once every 300 ms (a city's
  thousands of candidates), and again as each tile came (its new labels, those there already placed anew). It is
  now worked out over several frames, 2 ms of each, for the camera of the frame it started in, and shown once whole
  (MapLibre's `PauseablePlacement`); a tile's new labels wait for it, those there already following the camera
  meanwhile; at once when the map stops, as before. Over a drag of `vector-3d`, 0.8 to 1 ms of a frame (95th
  percentile) in place of 1.3 to 1.5, `vector-night` 2.2 to 2.3 in place of 2.8: on an M5, where the placement at
  once is short; its worst frame bounded by the budget on a slower device, where it grows with it.
- The WebGL2 fallback's start held the page: each pipeline's shaders compiled and its program linked one by one, the
  page waiting for each (`vector-3d`: 49 programs, 0.96 s of the main thread in them, long tasks of 1.8 to 2.4 s as it
  loads). A program is now linked without waiting, its status and uniforms read at its first use (`vendor/wgpu-hal`):
  the browser compiles them all meanwhile (`KHR_parallel_shader_compile`), and a pipeline never drawn is never waited
  for. The pipelines' creation takes 20 to 24 ms of the main thread, the long tasks 140 to 160 ms; the same images.
- Through a zoom, a vector style's tiles (`vectors()`) of the level left drawn under the new ones until the whole new
  view was there: two levels over each other (twice the draws, translucent fills twice as dark). A tile of an earlier
  view now goes as soon as the view's tiles over its ground are all there (its ancestor, or its descendants), and at
  once out of the view: no hole meanwhile. Over Paris (`vector-3d`), 18 tiles drawn on average through a zoom in
  where there were 30 (49 at most, now 27), none over another through a zoom out; 52 to 59 frames a second zooming
  out, 56 to 59 zooming in, the 95th percentile of the frames 16.8 ms where it was 33.3.
- The labels of an immersive session (#185): each eye placed its own, and the two placements faded them back and forth
  (a label doubled, half shown in both eyes); the head never still, they were placed in full every frame, some 4 ms of
  the main thread for the two eyes and the frame rate down from 60 to 9 fps on the example's Paris. They are now
  placed for the first eye, both eyes showing the same ones, in full every 300 ms at most and following the head in
  between, as while the map's camera moves: the labels cost nothing measurable in a session (1.9 ms for both eyes,
  with or without them).
- A map with buildings, 3D tiles or anything else solid stopped drawing once its canvas shrank (a smaller window, a
  panel opened beside it; an immersive session's eyes, smaller than the canvas): the copy of the depth that finds
  what is under a screen point read a buffer made for a larger one as rows of the new width, and the engine panicked.
  Only the copy's rows are read now.
- A vector style's fills of data-driven colors over the relief (`vectors()`, #351): in a tilted view, large bands of a
  neighbour's color crossed the slopes (OpenStreetMap's landcover over the Mont Blanc: rock over the glaciers). Each
  pixel's color is now found by its ground point, as the GeoJSON fills' are: the ground point under each pixel found
  once, the tile holding it found through the depth and the stencil (the box of its prisms), then its square's
  triangles tested from the last drawn back. The same image as `raster()`, on WebGPU and the WebGL2 fallback. A
  sublayer of one color costs nothing more; one of data-driven colors some 8 ms of GPU in a view of the Alps tilted at
  70°. The GeoJSON fills' pass reads half the texels it did (each triangle against its square's corner): 1.1 ms in
  place of 2.6 for 36 squares over the Mont Blanc.
- Fills over the relief in colors of their own (#351): polygons overlapping showed slivers of each other's colors in a
  tilted view, and side by side ones bands of a neighbour's (the nearest prism face behind the ground was at times a
  neighbour's). Each pixel's feature is now found by its ground point: located in its square of the layer's grid, then
  tested against that square's triangles from the last drawn back, in one pass over the screen. The last polygon drawn
  is on top as on flat ground, whatever the relief, in less GPU time than before (2.5 ms in place of 3.1 to 3.5 for
  36 squares over the Mont Blanc, tilted).

## [2.35.1] - 2026-11-15

With `isard-react-native` and `isard-map` (Python) 2.35.1.

### Fixed

- Without relief, the camera settled on the floor under its center measured on the first tiles loaded (#433), kept
  while the center stayed still however finer the tiles got: the same page opened twice could show its 3D Tiles from
  two different heights (`swipe-mesh`, 36 to 48 % of its pixels from a run to the next). The floor is measured again
  while tiles load, and once more as soon as all are there: the camera ends on the finest tiles, whatever came first.
- Two 3D Tiles layers on the same server: one could stay coarse and blurred for a minute or more (#435, the 2018 half
  of `swipe-mesh`). The first tiles asked in each frame were downloaded with a high priority: a layer asking a few at a
  time asked them all so, and the first batch of the other, mostly low, waited behind them (HTTP/1.1, six connections
  to a server). The high priority now goes to the tiles at the head of the view's wants, those already in flight
  counted: `swipe-mesh`'s 2018 mesh sharp in 22 s in place of 60 to 66, the 2022 one in 39 to 44 in place of 16 to 22.

## [2.35.0] - 2026-11-14

With `isard-react-native` and `isard-map` (Python) 2.35.0.

### Added

- 3D Tiles changes of level faded with `loading: 'smooth'` (#428), as the rasters' tiles fade in and as
  3DTilesRendererJS's `TilesFadePlugin`: a tile that comes fades in over 200 ms, the one it replaces stays drawn while
  it fades out, over the complementary pixels (dithered: each pixel one level or the other, the depth right, no
  blending). A parent replaced by its children no longer pops as the camera moves in, nor the children as it moves out.
  The tiles fading out are drawn as stand-ins (the stencil), kept loaded meanwhile; splats change at once.
  `loading: 'immediate'` (the default) changes them at once, as before.

### Changed

- A 3D Tiles mesh's vertices are 12 bytes on the GPU in place of 20 (#426): their positions in 21 bits an axis within
  the tile's box (a box of 10 km in steps of 5 mm), their texture coordinates in 16 bits within their range, quantized
  in the decoding workers and read back in the vertex shader. The IGN's buildings (Bâtiments 3D) over Paris in 34.8 MB
  of GPU memory in place of 49.5; Strasbourg's photomesh, mostly its textures, 713 MB in place of 743. The same image
  on WebGPU and on the WebGL2 fallback. The models (`addModel`), their skins and morph targets, keep f32.
- A 3D Tiles tile's opaque JPEG and PNG textures compressed on the GPU (#427): decoded in the workers, their mipmaps
  made there and each level compressed in BC1 (desktops) or else ETC1 (phones, read as ETC2 RGB), half a byte a pixel
  in place of four (the encoders in Rust, in the 3D Tiles module: 3 to 6 ms a 512 × 512 texture on a laptop).
  Strasbourg's photomesh in 151 MB of GPU memory in place of 713, the image within some 40 dB. An image with
  transparent pixels, sides that are not multiples of 4, or a GPU with neither format keeps RGBA8, as a layer with
  `compressTextures: false` (`addTiles3d`); KTX2 textures are transcoded as before, a model's (`addModel`) textures
  kept as decoded.

## [2.34.0] - 2026-11-13

With `isard-react-native` and `isard-map` (Python) 2.34.0.

### Added

- The camera kept out of the relief (#414): tilted towards a hill between it and the point it looks at, or zoomed in
  close on a slope, the eye went under the ground and showed it from inside. It now tilts up, that point, its zoom and
  bearing kept, until the eye stands `clearance` metres above the relief under it (2 by default, never closer than the
  near plane), and zooms out straight down if that is not enough. On by default: `collisions: { ground, clearance }`,
  `map.setCollisions`; `{ ground: false }` lets it through.
- The camera kept out of the buildings, an option (#414): `collisions: { buildings: true }`. What stands between the
  point it looks at and its eye (3D Tiles, extrusions, models) is measured along that line after each frame (a probe
  drawn after it, the layers alone, read back a frame or two later), and an eye among the buildings (under the tops
  round it, measured looking down at it, or less than a quarter of its distance over them) comes in to stand
  `clearance` metres before it, its pitch and bearing kept, as a game's camera following a character: following a van
  down a street (`follow`), the camera stays in the street rather than over the roofs. An eye high over the city stays
  where it is, whatever hides the point it looks at (the Arc de Triomphe seen from above, its vault over the center). A camera the application sets is drawn so, its own zoom and pitch kept
  (`getCamera`, the next frames from them again); one the user moves stays where the collisions put it.
- `targetFrameRate` and `map.setTargetFrameRate(rate)`: the frames a second a map draws at most, as Cesium's, none by
  default (the display's rate), for a map that keeps moving on a laptop on battery or a phone (#415). The frames are
  drawn on the display's refreshes that fall on its beat; the clock, flows and models' clips step in those only;
  `quality: 'auto'` judges the frames against it.
- `addPointCloud({ verticalOffset })`: metres added to a point cloud's altitudes where it stands (after `verticalScale`
  and the geoid), a scan not georeferenced set on the ground. The example A Potree point cloud: iTowns' lion, its
  floor at 2.55 m, set on the ground and framed whole (it floated over the map, the camera on the ground under it at
  zoom 22, the lion cut at the top of the screen).

### Changed

- The buildings (`addExtrusions`, the vector tiles' `extrusions`) are drawn nearest the eye first: the walls behind
  the first ones are hidden by the depth test before they are shaded. globe-ign on an integrated GPU (Intel UHD,
  Chrome): the buildings 5.3-5.6 to 4.7-4.8 ms a frame, the scene's depth 3.2-3.4 to 2.8-2.9, turning at 49-50 frames a
  second in place of 47-48, tilting at 40-41 in place of 36-37.
- During a flight (`flyTo`, `easeTo`), the 3D Tiles skip the levels flown through, whatever the `loading` mode: a tile
  is asked only where no tile above it is ready to stand in (no hole), then the destination's tiles, in advance; no
  sibling prefetched. Strasbourg's photomesh flown into the cathedral: 166 requests in place of 191-197 (174 MB
  downloaded in place of 193-201), whole in 18.5-22.5 s in place of 21-23; flown back out, 64 in place of 102-106; no
  download aborted (4 to 19 before). A drag or a zoom by hand loads as before.
- A 3D Tiles ADD tile drawing a mesh of its own leaves out a child where it already meets the error, its error seen
  from the child's distance, as Cesium and 3DTilesRendererJS do: fewer tiles asked and drawn in an ADD tileset with
  geometry at every level (point clouds cut in levels). A download kept for its grace out of view takes no turn from
  the tiles in view.
- A 3D Tiles mesh's indices are 16-bit where its vertices fit (fewer than 65,536), on the GPU and on their way from
  the decoding workers: the IGN's buildings (Bâtiments 3D) over Paris at zoom 15, the same 414 tiles, in 392 MB of GPU
  memory in place of 429. A photomesh's memory, mostly its textures, hardly changes.
- A 3D Tiles tile with a box or a region for its bounding volume is culled and measured by that box (in the view's
  frame at its center), no longer by the sphere around it: a flat tile, a city's a kilometre wide and tens of metres
  high, was seen as near as its sphere's surface, hundreds of metres above it, and refined too soon. Strasbourg's
  photomesh at zoom 18.5, tilted 45°: 97 tiles drawn in place of 115, 870 MB of GPU memory in place of 990, 195
  requests in place of 240 (205 MB downloaded in place of 252), whole in 18.5 s in place of 25, the same detail on
  screen. The tiles of over 10 km keep their sphere.
- A 3D Tiles or point cloud download out of view is aborted once it has stayed out of view for a second (`GRACE_MS`),
  no longer at once: a pan back and forth finds it done, not asked again (Strasbourg's photomesh: 4 to 6 downloads
  aborted, none now).
- The documentation's header has a QGIS tab, to the plugin's guide.
- The QGIS plugin describes isard as a WebGPU map engine with a WebGL2 fallback, no longer as WebGL2.
- Potree 2.0's BROTLI nodes decoded twice as fast (brotli-decompressor 6): the iTowns lion's 1624 nodes, 44 MB
  compressed, in 277 ms in place of 575 in WebAssembly, the same bytes out. The Potree module is 5 KB larger (gzip).
- A line's piece over the relief is drawn in as many parts as the relief bends along it (its altitude at its
  quarters against the straight line between its ends: one part on flat ground, at most 8), no longer always 8: PLAN
  IGN's streets over Paris's relief (globe-ign) 11.2 to 8.7-9.6 ms of an integrated GPU's frame (Intel UHD, Chrome).
  Line layers and vector tiles alike; a line over a ridge follows it as before.
- A tile split by the previous frame's selection stays split until it measures its size over 1.15: no flicker
  between two levels as the camera rests or slowly moves at their boundary (raster layers, the relief's ground, the
  vector tiles, which `vectorTilesInView` now asks with those it gave last). A tile splits where it did, never later:
  nothing is coarser than before.
- The tiles loaded first are those the view looks at, along its real axis: a street-level view's (`setFirstPerson`)
  ahead of the eye where it was under its feet, a camera's over the relief toward its center.

### Fixed

- The labels' matching across tiles of other levels (2.32.0) looked through every label of the same boxes for each
  new one (a city's house numbers, its icons alone): a vector map's labels took seconds to set as its tiles came in.
  They are matched in a grid of their anchors now: over Paris by night, 0.8 s in place of 3.7 s a 6 s drag, 24 in
  place of 17 to 20 fps (Intel UHD, Linux); the streets' wind holds 40 to 47 fps zooming in and out a minute, where
  it fell to 30.
- A vector basemap's labels blinked as the camera moved, the streets' names most of all: a label that only just fit
  against another lost its place a pixel later and took it back at the next placement, fading out and in. While the
  camera moves, a label shown is now tested 5 pixels smaller on each side than one that is not, and keeps what the
  placement showed of it when its tile changes level; a still view is placed as before. Over Paris (OpenFreeMap
  Liberty, 8 s of each move), the labels hidden and shown again within a second fall from 47 to 12 panning, 74 to 21
  turning, 26 to 12 tilting and 43 to 26 zooming, and from 120 to 21 turning by night; a few more labels show while
  it moves.

- A polar view (and any projected plane) moved at some 7 fps over a kilometre grid: the squares in view of a line,
  fill or network layer were found by going down a quadtree to each square, each block projected at nine points, a
  projected plane's projection costing a few logarithms and arctangents a point. A block inside the frustum whole now
  gives all its squares at once: 16.7 ms a frame in place of 150 to 200 while moving (Intel UHD, Linux), the pointer's
  position over the map 0.8 ms in place of 4 to 6.6.

## [2.33.0] - 2026-11-12

With `isard-react-native` and `isard-map` (Python) 2.33.0.

### Changed

- On a projected plane (Lambert-93, a UTM zone, a polar grid), a raster tile is drawn as a grid of 16 × 16 cells, as on
  the globe, where it was two triangles: its edges follow the projection's curves (cracks at the poles before).
- A GeoJSON fill over the relief (#251): its shadow volume's prisms held to the ground under each square of its grid,
  its lowest and highest as the relief has loaded them (read again as it loads more), as the vector tiles' are, in
  place of the body's whole relief: 20 % less GPU time for a layer of 2400 polygons over the Alps in a tilted view
  (3.7 to 3.8 ms in place of 4.4 to 5.1, 1864 × 943). Each vertex carries its square (copied where two squares share
  it), the squares' heights a table the vertex shader reads.
- On a touch screen (a phone, a tablet), the workers and the decoded vector tiles they keep are capped at
  `'medium'`'s whatever the quality (two, 64 MB), its pixels and shadows kept: `'auto'` starts high and a fast phone
  never steps down, its four workers holding some 830 MB over Paris tilted 65° (#248), 625 MB now.

### Added

- OGC API - Tiles vector tilesets in another tile matrix set (#252): `ogcSource(url, { tileMatrixSet })` takes one
  (Lambert-93, a UTM zone, a polar grid, `WorldCRS84Quad`… a CRS built into isard) as a style's source, its tiles
  redrawn as Web Mercator ones by the map's workers (`regrid:` URLs): each made from the source tiles of about its
  size, their features cut to their tile, every point taken through the CRS, cut to the Mercator tile and its buffer.
  The example Vector tiles in another grid. `ogcSource` takes `tileMatrixSet` as `ogcMapTiles` does.
- Polar views (#252): `projection: 'EPSG:3413'` (NSIDC's north), `'EPSG:3995'` (the Arctic's), `'EPSG:3031'` (the
  Antarctic's), `'EPSG:32661'` and `'EPSG:32761'` (UPS), the map drawn flat in a polar stereographic projection (the
  conformal conic's limit at the pole, placed on the GPU as Lambert-93 is), up to Web Mercator's 85.05°. The five
  grids built in as CRSs too (`polarStereographic`): `addCrsGrid`, `CoordinatesControl`, `reproject`. The example A
  polar view.
- NITF (#267, NITF 2.1, STANAG 4545): `map.addNitf({ url })`, a file's images placed by their corners (IGEOLO, or a
  frame's coverage section) as raster layers, reprojected as a WMTS's grid, coarser levels drawn from their blocks:
  uncompressed (`NC`, `NM`: grey, colors through look-up tables, RGB), JPEG blocks (`C3`, `M3`), and CADRG and CIB
  frames (`C4`, `M4`: their RPF sections, 12-bit codes into 4 × 4 kernels into the band's colors), masked blocks left
  out, decoded in the workers. `parseNitf`, `blockPixels`, `jpegBlock`, `nitfGrid`. The example NITF images (a
  CADRG-like frame of PLAN IGN and the ortho in JPEG blocks, on isard-data).
- GeoPackage (#267, the DGIWG profile's files): `map.addGeoPackage({ url })`, its tile tables as raster layers, each in
  its own grid and CRS reprojected into Web Mercator (its tiles read in the workers, `gpkg://` URLs);
  `openGeoPackage(url)`: `contents()`, `crs(srsId)`, `grid(table)`, `tile(…)`, and `features(table)` as GeoJSON in
  longitudes and latitudes (its geometry blobs read: `parseGeoPackageGeometry`, `parseWkb` with Z and M). The file
  read in place, as an MBTiles file. The example A GeoPackage (Briançon: PLAN IGN in its Lambert-93 grid and the forts,
  on isard-data).
- MBTiles (#267): `map.addMbtiles({ url })`, an MBTiles file read in place, no SQLite library: its database pages by
  range requests as the tiles need them (a `blob:` URL read whole), a tile found through the file's index in the
  `tiles` table or the `map` and `images` of a deduplicated file, its overflow pages in one request; images as a
  raster layer, `pbf` vector tiles in the map's workers drawn with a style (`basicStyle` of their layers by default).
  `mbtiles://` URLs for `addRaster` and style sources. `SqliteFile` and `mbtiles` exported. The example Tiles in
  MBTiles (Briançon, PLAN IGN's images and OpenFreeMap's vector tiles, on isard-data).
- DTED elevations (#267): a `.dt0`, `.dt1` or `.dt2` URL (levels 0 to 2) as the relief or one of its `sources`,
  read whole on first use and sampled into the engine's tiles, its voids and the land beyond its degree left to the
  sources before it. `format: 'cog' | 'dted'` for a `blob:` URL of a file dropped on the page; `attribution` credits
  a relief or a source given by its URL. The example Elevations from DTED (a cell of the Mont Blanc's degree made
  from the Copernicus DEM, on isard-data).
- Military symbols and tactical graphics (#266), `isard/military`: `addMilitarySymbols`, points drawn as their APP-6 /
  MIL-STD-2525 symbols from their codes, in letters (2525B and C) or digits (2525D and E, APP-6D and E), built by
  milsymbol (MIT; the application's, handed over: isard imports none) into the map's icons, their anchor on their
  point, decluttered as labels, at their height. `tacticalGraphic`, `mergeTactical`, `addTacticalGraphics`: boundaries
  with their echelon, phase lines, axes of the main and supporting attacks, assembly areas, objectives and areas from
  their codes in either form and their control points, colored by identity, dashed when planned. React Native's page
  and the Python widget load `isard/military` and milsymbol (`ref('milsymbol:default')`). The page Military symbols,
  the example A tactical situation.
- Volumes between a floor and a ceiling (#265): `map.addVolumes`, polygons as they are, points as circles of a
  `radius`, lines as corridors of a `width`, each floor and ceiling above the ground (following the relief) or the sea;
  translucent, shaded, their floors' and ceilings' edges drawn along the walls, hidden by the relief before them,
  picked; on WebGPU, the WebGL2 fallback and the globe. `VolumeLayer.at` and `along` test a point or a track against
  them; `flightLevel`, `rangeRings`, `volumeShapes`, `circleRing`. The page Volumes, the example Airspace volumes.
- A sensor's coverage volume in 3D (#264): `setViewshed({ volume: true })`, the space within the observers' reach
  drawn as a haze up to the scene, what they see of it in the visible color, what the relief, the buildings or the 3D
  Tiles hide in the hidden one, fainter, the sphere's shell lit where the camera's ray enters it; within the cone's
  angles when it looks one way. On WebGPU and the WebGL2 fallback, a march of 40 steps a pixel in the viewshed's pass.
  The example A radar's coverage shows it (_In space_).
- Immersive views (WebXR, #185): `map.enterXR('immersive-vr' | 'immersive-ar', { center, altitude, scale, heading,
lift })` and `GeoMap.xrSupported(mode)`, the map in a headset (the city round you at 1:1) or laid in the room (a
  table at 1:2000). Through the WebGL2 fallback (`renderer: 'webgl2'`): the session's `XRWebGLLayer` on the map's own
  context, each eye drawn as the map's frame is (`Engine.renderXr`, `render_view`) into a texture of its own, then
  laid into the layer's framebuffer (wgpu-hal's external framebuffer, isard's fork: `texture_from_external_framebuffer`)
  or the canvas. The example _Immersive views_; tried in Meta's Immersive Web Emulator. Not yet: the labels,
  controllers, AR's hit-tests, WebGPU's binding.
- Positions in MGRS and UTM (#263): `toMgrs`, `fromMgrs` (the middle of the square the text names), `toUtm`, `fromUtm`,
  `utmZone`; `map.addMgrsGrid()`, the zones and bands far out, the 100 km squares named, then 10 km and 1 km lines
  labelled with their kilometres; `CoordinatesControl({ crs: 'MGRS' })` and `'UTM'`; the search box reads an MGRS
  position. The guide MGRS and UTM, the example Positions in MGRS.
- `bun run perf phone`: an iPhone emulated over Paris tilted 65°, twelve long moves, what isard holds after each (its
  JavaScript heaps, the page's and its workers', their WebAssembly memories, its GPU memory) checked against 768 MB,
  the browser process's footprint told besides (#248).

## [2.32.0] - 2026-11-11

With `isard-react-native` and `isard-map` (Python) 2.32.0.

### Added

- Shader layers (#254): the page's geometry drawn with its own WGSL among the layers (`map.addShaderLayer`,
  `<Layer type="shader">`), through the map's pipelines, so on WebGPU and on the WebGL2 fallback alike. The page gives
  its vertices' attributes (per vertex or per instance), indices, counts, uniforms and textures; its WGSL defines
  `vertex` and `fragment`, `isard_clip` placing a point in metres around an anchor, exact at any zoom, and
  `isard_color` its feature in the picking. Solid (by default an opaque one): it casts the sun's shadows, hides the
  labels behind it, stands under the pointer and in the viewshed. Pickable as the map's features (`index`: the
  feature the shader gives). The example _A shader layer_.

- The camera's gestures configurable, as iTowns' and MapLibre's controls (`gestures` among the map's options,
  `map.setGestures`, `map.getGestures`): each one on or off (`dragPan`, `dragRotate`, `rotateAroundPointer`,
  `scrollZoom`, off letting the page scroll, `doubleClickZoom`, `touch`, `keyboard`, `inertia`) and their speeds
  (`zoomSpeed`, `rotateSpeed`, `flySpeed`). At street level (`setFirstPerson`), a free flight on the keyboard: W, A, S,
  D (Z, Q, S, D on AZERTY: the keys told by their place), E and Q up and down, Shift four times as fast, 10 m/s at 10 m
  above the ground. The example _Camera controls_.

- A flat view in a UTM zone (#252), as iTowns' `PlanarView`: `projection: 'EPSG:5490'` (the Antilles' RGAF09 UTM 20 N),
  French Guiana's (2972), Réunion's (2975), Mayotte's (4471), Saint Pierre and Miquelon's (4467), any UTM zone of
  WGS 84 or ETRS89. The transverse Mercator is conformal: the GPU sums its power series in a point's isometric offset
  to the view's center (five terms, worked out in f64 as the view moves, within a tenth of a pixel over a territory),
  the projection itself (Krüger's series, exact to the millimetre) placing the camera and the picking. The overseas
  grids are built in CRSs too (`getCrs('EPSG:5490')`, `addCrsGrid`, `CoordinatesControl`). The example _Overseas in
  UTM_.

- Models (#277): their morph targets' weights played with their clips (glTF `weights` channels), the vertices of the
  primitives with targets blended again as the weights change (a face's expressions, a shape that swells); a model
  without animations drawn at its targets' weights at rest. `map.follow(layer, index, { zoom, pitch, turn })`: the
  camera following an instance along its path, turned with it from behind, `map.follow()` stops (the _Models along
  paths_ example follows the van picked with it). The _glTF models_ example has Khronos' morphing cube.

### Changed

- A vector basemap's tiles are drawn with the style at the view's zoom (the level of the tiles at its center, which
  stay as they were), as MapLibre styles every tile, whatever their level, their widths scaled to their size: a tile
  coarser far away in a tilted view, or standing in for the next level while it loads, looks as its neighbours do (the
  buildings, colors and widths of the same zoom; before, each at its own level's, a patchwork while zooming slowly).
  Past 0.6 of a level from it, the tiles are drawn again, those shown kept until replaced.
- In a tilted view, a tile far away grows on screen up to twice its size (four times before): the images toward the
  horizon (their labels, the lines drawn in them) half as enlarged, for a few more tiles (95 instead of about 90 at 70°
  over Paris on a 1575 × 855 map).

- A relief of several sources (`terrain: { sources }`) fetches a tile's sources from the top down, until one
  replaces every altitude under it: the IGN's relief over the worldwide Terrain Tiles fetches the IGN's alone inland,
  both at a border or the coast (each source fetched for every tile before).

- On the WebGL2 fallback, the Gaussian splats are sorted in the decoding workers (the 3D Tiles module's
  `SplatCenters`: each tile's centers sent once and kept there), their order written as it comes back a frame or two
  later: no longer on the main thread, nor half a million splats a frame at most (a turn of _A square of Paris in
  splats_: 0.5 ms of CPU a frame, 2.5 ms before). Without a worker pool, on the main thread as before.

- `map.setDoubleClickZoom(enabled)` and `map.setRotateAroundPointer(enabled)` are `map.setGestures({ doubleClickZoom })`
  and `map.setGestures({ rotateAroundPointer })`, the `keyboard` option `gestures: { keyboard }`.

### Fixed

- Labels no longer blink as the camera turns or zooms: the same label of a tile of another level (its anchor a little
  apart, as that tile's coordinates place it) is matched with the one shown, its text's and icon's boxes the same,
  its anchor within some 40 m (800 m along a line), and keeps its opacity, as MapLibre's cross-tile index does; it
  faded out as its double faded in.

- The lines of vector tiles drawn as geometry (`vectors()`) lie on the ground in a tilted view, as MapLibre's and the
  image basemap's: as wide as the style says at the view's center, wider nearer the eye, narrower farther. A street
  close to the camera (a van followed at street level) was as thin as one at the horizon, under the models on it.
- Lines of sight from a sharp summit measured: an end whose relief drawn stands far under the relief's copy (a coarse
  tile under the Aiguille du Midi, 90 m) was taken for the plane drawn before the relief arrived, and never measured;
  the example _Lines of sight_ waited in vain (its measures timed out, no line drawn). Only what stands near 0 is that
  plane now.
- Over relief, the tiles whose summits rise into view from under the screen's edge are drawn: the selection lifts
  each tile to the highest ground loaded under it (or under its nearest ancestor), no longer to twice the altitude of
  the screen's center alone (a valley at the center, summits round it).
- The example _Lines of sight_: each point named, the relief under the line picked drawn as a profile, the IGN relief
  composed over the worldwide Terrain Tiles and its orthophotos over Sentinel-2 (Italy beyond the massif neither
  flat, streaked, nor blank).

- On the WebGL2 fallback, a ground shader whose uniforms do not fill a multiple of 16 bytes (the _Relief_ example's: a
  `vec2f` and an `f32`) compiles: its struct padded to its buffer's size.

- On a closed network (#262), after a review of 2.31.0:
  - the overlays' styles (controls, popups, markers) are no longer in a cascade layer: a page's CSS resets (Tailwind's,
    Bootstrap's) won over them whatever their specificity. Still constructable style sheets, which a strict Content
    Security Policy lets in;
  - a refused glyph server leaves blank characters, as a missing range does, rather than the layer's labels and an
    unhandled rejection;
  - refused 3D Tiles and point clouds are not asked again every few seconds (their tile empty, their root tileset or
    file given up), as the raster and vector tiles already were not;
  - the engine refuses a request when the page's check throws (an `onRefused` that throws let it go), and a report
    that sets the rules again no longer stops it;
  - the workers report their refusals on a channel of the page's own: never in another tab's `onRefused`;
  - a relative URL is checked against the page's `<base>`, as `fetch` resolves it;
  - `setAllowedOrigins` keeps its `onRefused` when called again without one;
  - `isard-assets` refuses a bad `--last-code`, an empty `--only` or an unknown flag (its usage, exit 1), takes
    `--flag=value`, leaves a style's sprite its server's URL when the server has none, and keeps a sprite URL's query
    after its suffix; the bill of materials gives its licences as SPDX expressions, without the procedural macros
    (they run at the build, they are not in the modules).

## [2.31.0] - 2026-11-10

With `isard-react-native` and `isard-map` (Python) 2.31.0.

### Added

- On a closed network (#262): `setAllowedOrigins(origins, { onRefused })`, the origins isard's requests may go to,
  the page's always among them, for the whole page as `setRequestHeaders`: every request the page, its workers and its
  engine make elsewhere (a default on a third-party host: the OpenFreeMap styles, the Terrarium relief, the Draco and
  Basis decoders, web-ifc) refused before it goes out, its tile or layer left empty, and reported (`onRefused`, by
  default a warning once per origin). The engine's modules, the decoders' and a video's sources are checked too.
- `npx isard-assets <folder> --base <url>` (#262): the files isard takes from third-party hosts by default gathered
  into a folder for a closed network, where the internet is reachable: the Draco and Basis decoders, web-ifc, the
  labels' fonts, OpenFreeMap's and PLAN IGN's styles with their sprites and fonts, the styles rewritten to take them
  from the folder (their sources left for the network's tile server); what to give the map printed. The guide _On a
  closed network_: the allowed origins, what is fetched from where by default and the option that moves it, the files,
  a Content Security Policy.
- The example _A closed network_ (#262): the map's requests kept on the network's servers (`setAllowedOrigins`),
  PLAN IGN's style, sprite and fonts from a folder gathered by `isard-assets`, OpenStreetMap's tiles refused and
  counted. In the visual tests, a request of an example on a closed network to an origin it does not allow fails it.
- The audit on a closed network (#262): a bill of materials with each release (`isard-<version>.cdx.json` on its
  GitHub release, CycloneDX 1.5, `scripts/sbom.ts`): the crates of isard's WebAssembly modules, each with the modules
  it is in and its licence, and the Python package's dependencies; made on every pull request too. The example _A
  closed network_ under a strict Content Security Policy (no `'unsafe-eval'` nor `'unsafe-inline'`), the visual tests
  failing it on anything the policy refuses (its overlays' styles are constructable style sheets now, in a cascade
  layer of isard's, `@layer isard`, the application's rules winning whatever their order: no `<style>` element). The
  guide's _The browser's own lock_ and _The audit_.

## [2.30.0] - 2026-11-10

With `isard-react-native` and `isard-map` (Python) 2.30.0.

### Added

- A raster's mask from data on the map (#250): the polygons of a vector tiles' source layer (`mask: { vectorTiles,
layer, filter }`), another raster's alpha (`mask: { raster }`) or its altitudes within a range (`mask: { raster,
range, encoding }`: land and sea from a relief's PNG tiles). Each tile's mask is an image of the tile (drawn by the
  vector tiles' workers, or the other raster's), read first: a tile wholly out of it not fetched, one wholly in it drawn
  as it is, the others cut in the page. The _Raster within an area_ example takes its mask from the vector tiles' water
  too.
- The example _A Shapefile_: the communes around Lyon from a zipped Shapefile of the IGN in Lambert-93, reprojected,
  colored by their population; a Shapefile of the user's dropped on the map or opened (its zip, or its `.shp` with its
  parts), added the same way. `shapefile(url)`, a source of `isard/react` (`useSource`).

### Changed

- The examples' vehicles (_glTF models_, _Models along paths_): Kenney's van (the Car Kit, CC0) in place of Cesium's
  milk truck, at its real size, its wheels turning in a clip added to it, served from isard-data.

### Fixed

- Fill layers over the relief whose features have colors of their own (a ramp, a color each): in a tilted view, parts
  of a feature showed a neighbour's color, in bands (#351). The shadow volume's count says that a pixel's ground lies
  in a prism, not in which, and the first face drawn colored it: each pixel's feature is now found before the frame,
  the prisms' faces behind the ground (the relief's depth) drawn into a texture of their own, the nearest kept, which
  is the prism holding the ground point's. One color for the layer draws as before. The effects read those fills' ids
  over the relief too (`ids`).

## [2.29.0] - 2026-11-09

With `isard-react-native` and `isard-map` (Python) 2.29.0.

### Added

- Effects over the frame (#182): `map.addEffect({ wgsl, depth, order, values })`, the application's passes in WGSL
  over the whole frame once it is drawn, one after the other in their order, each reading the image of the one before
  and, with `depth`, the scene's depth (`color_at`, `depth_at`, `position_at`, `distance_at`, `fx.values`); through
  WebGPU and the WebGL2 fallback. One that does not compile is reported and left out. `setValues`, `setEnabled`,
  `remove`; `<Effect>` in React. The frame is drawn into their textures only while one draws. The example _Effects over
  the frame_.
- Effects over the frame read the features' ids (#182): `ids: true`, the layers drawn once more each frame as the
  picking draws them, `layer_at(p)` and `feature_at(p)` in the WGSL (a layer's `id`, a hit's `index`): the selection
  outlined or tinted. The pickable layers, and the fills on flat ground (GeoJSON and vector tiles, picked on the CPU).
  The _Effects over the frame_ example outlines the feature under the pointer.

### Fixed

- The ground shader's compile errors read from their WebGPU error scope at once: popped later, another scope pushed
  meanwhile made wgpu panic.

## [2.28.0] - 2026-11-09

With `isard-react-native` and `isard-map` (Python) 2.28.0.

### Added

- A flat view in Lambert-93 (#316, iTowns' `PlanarView`): `projection: 'EPSG:2154'`, or a CC zone (`'EPSG:3942'` to
  `'EPSG:3950'`), in `GeoMap.create` and `setProjection`. The data keeps its Web Mercator form; each point is placed on
  the plane of the conic projection as it is drawn, on the GPU from its Mercator offset to the view's center (the conic
  is a function of Mercator's two coordinates: as precise as Web Mercator's plane at street level), on the CPU for the
  picking, the coordinates under the pointer and the camera's moves. A zoom level has the metres per pixel of Web
  Mercator's at the latitude of origin, wherever the view goes. The Lambert-93 example switches its view.
- In a Lambert-93 view, glTF models turned by the meridians' convergence where they stand and at the plane's scale (3D
  Tiles, point clouds and custom layers through their east-north-up frames); `map.projected(point, crs)`: the easting
  and northing under a screen point (#316).
- OGC API - Tiles: map tilesets in any tile matrix set, not only Web Mercator's (#252). Their definition (the OGC 2D
  Tile Matrix Set in JSON, 17-083r4: CRS, matrices, axis order) is read from the tileset's `tiling-scheme` link with
  the tileset's limits, and `ogcMapTiles` gives it as the raster layer's `grid`, reprojected by the map as a WMTS in
  another CRS is (`WorldCRS84Quad`, Lambert-93 grids; a CRS not built in named by `registerCrs`). `tileMatrixSet`
  picks a tileset of a list (by default its Web Mercator one, else the first).
- The poles on the globe (#252): a raster whose grid reaches past Web Mercator's 85.05° (longitudes and latitudes, a
  polar grid) fills the polar caps, each pole's image an azimuthal view of it planned and reprojected by the workers
  as the tiles are (1024 pixels a side), laid on the sphere in the layers' order with their opacity and saturation,
  over the globe's color that showed there before. At the datum, without relief.

### Changed

- `vectors()`: the fills' patterns over the relief on the globe read on the ground under each pixel, as on the plane
  (their average color before); `fill-translate` and `line-translate` move the geometry along the ground, as MapLibre
  does, foreshortened in a tilted view (on the screen before) (#255).

### Fixed

- `map.report()` judges the frames on their mean interval (`frames.interval.mean`, new; `frames.fps` from it), not
  their median: frames alternating between one and two refreshes (a median of 16.7 ms, 44 a second) were reported at
  60 a second, the GPU taking them unseen. The GPU or the main thread is found holding the map back as soon as the
  frames miss the display's rate (under 55 a second), not only under 40: Firefox's WebGPU at 40 a second, its GPU 26 ms
  a frame, read "nothing". Every spread of the report (`MapReportSpread`) gives its mean.

## [2.27.0] - 2026-11-09

With `isard-react-native` and `isard-map` (Python) 2.27.0.

### Added

- An orthographic camera (`orthographic: true`, `map.setOrthographic`): on the plane, the view through parallel rays at
  the scale the perspective has at the center, a plan or a section without vanishing lines (iTowns'
  `OrthographicCamera`); the tiles measured at that scale everywhere, the labels of one size, hidden by the scene at
  their depth. The section box example toggles it.

### Fixed

- The WebGL2 fallback in Firefox (#288), at its source: wgpu's GL backend (vendored) copies an image with its own
  layout, not the one the last buffer copy left to the context, which Firefox refused (tiles missing or another
  tile's in their place). isard no longer writes a row of each image before copying it: a write less a tile.
- The world's copies (zoomed out wider than the world, 2.26.0): picked on every copy; each layer of a copy no longer
  covered by the next copy's ground (features missing on a copy); a tilted view a few levels in no longer draws copies
  for the few rows of pixels of ground past a quarter of a world (the GPU's time of a frame at zoom 5 to 7 and a pitch
  of 85 from 12–27 ms back to 2.7 ms).

## [2.26.0] - 2026-11-09

With `isard-react-native` and `isard-map` (Python) 2.26.0.

### Added

- Custom layers picked (#331): a layer with a `pick(point)` is found by `map.pick` and `map.pickFeature` where what it
  drew shows, at its depth in the `'3d'` mode (before what stands behind it, hidden by what stands before), the hit's
  `object` what its `pick` answers. `isard/three`'s scenes are: the hit's `object` three's nearest `Intersection`.
- Working in Lambert-93 (#316): `map.addCrsGrid()` (a projected CRS's grid, Lambert-93's kilometric one by default,
  its step fitted to the zoom, labelled), `CoordinatesControl` (the pointer's coordinates in a CRS, copied by a
  click), `NavigationControl({ north: 'EPSG:2154' })` and `map.gridNorth(crs)` (its grid north up), the search bar
  reading coordinates typed (degrees, else in its `crs`, Lambert-93 by default: `typedCoordinates`). The example
  Lambert-93 data with them; a guide, Working in Lambert-93.
- Potree 1.x point clouds (#330): `addPointCloud({ url: '…/cloud.js' })` (PotreeConverter 1.4 to 1.8), traversed as
  an EPT is: its hierarchy files (`.hrc`) loaded as reached, each node's file decoded in the workers, interleaved
  records (`.bin`, positions from the node's corner) or a LAS or LAZ file.

### Fixed

- The relief past the edge of its coverage (the IGN's, France's only): the altitudes its server mixes with its no-data
  along the edge left out, the ground served going on past it, a tile not served at all taking its ancestor's. No
  more walls and pits a thousand metres deep at the borders, under the Mont Blanc's Italian side.
- Zoomed out wider than the world on the flat map, the world is shown again on each side, as MapLibre does: its tiles,
  features and labels, once on every copy. The labels of a tile drawn on its copy of the world nearest to the center
  are, each label on that copy too (some were a world away from their tile).

## [2.25.0] - 2026-11-08

With `isard-react-native` and `isard-map` (Python) 2.25.0.

### Added

- Potree 2.0 point clouds (#310): `addPointCloud({ url: '…/metadata.json' })`, its hierarchy's chunks and nodes read
  by ranges of `hierarchy.bin` and `octree.bin`, traversed as a COPC file is; nodes `DEFAULT` (interleaved) or
  `BROTLI` (attribute after attribute, Morton-coded positions and colors), the latter decoded by the Potree module
  (`isard_potree_bg.wasm`: the point cloud module with Brotli, loaded with the first such node only). A cloud's CRS
  from a proj4 string too (Lambert-93, the UTM zones, `+init=epsg:`). The example A Potree point cloud: iTowns'
  sample lion, stood in the Tuileries.

- EPT point clouds (Entwine Point Tile, #310): `addPointCloud({ url: '…/ept.json' })`, its octree traversed as a COPC
  file's (the same budget and error), its hierarchy files loaded as the traversal reaches them, each node's LAZ file
  decoded in the workers. LAS 1.0 to 1.4 and point formats 0 to 3 read besides 6 to 8 (EPT's nodes are often LAS
  1.2). The example An EPT point cloud: the USGS's LiDAR of Los Angeles, 75 billion points.
- 3D Tiles' instanced models and composite tiles (#311): an i3dm's glTF repeated at its instances (positions plain or
  quantized, around `RTC_CENTER`; turned by their up and right normals, plain or oct-encoded, or to east-north-up;
  scaled), each instance picked as its feature (`BATCH_ID`, the batch table's properties); a cmpt's tiles (b3dm, i3dm,
  pnts, cmpt) decoded in turn and drawn together. Decoded in the workers (an i3dm whose glTF is a URL is said, not
  read). Tested on CesiumJS's instanced and composite tiles.
- A WFS followed as the camera moves (`map.followWfs(layer, { typeName })`, #312), as iTowns' `WFSSource`: the
  features of the tiles in view at one level requested box by box, cached, the requests of tiles left behind
  cancelled, handed to a fill, line, circle or extrusion layer as they arrive; the Géoplateforme's WFS or any WFS 2.0
  with GeoJSON output. The example A WFS followed: the BD TOPO's buildings of Paris, never the whole city at once.
- Shapefile and CSV (`isard/formats`, #313): `loadShapefile` reads a zip of its parts or a `.shp` and its parts beside
  it, `parseShapefile` its parts' bytes: points, lines, polygons with holes, altitudes, the `.dbf`'s attributes in the
  encoding its `.cpg` or `.cst` names, reprojected from its `.prj` (`crsOfWkt`: an EPSG code, Lambert-93 by its ESRI
  name, a Lambert Conformal Conic or Transverse Mercator from its parameters, latitude-first axes). `parseCsv`: a point
  a row from its coordinate columns, or the geometry of its WKT column (`parseWktGeometry`). Tested on the BD TOPO and
  ADMIN EXPRESS as the Géoplateforme's WFS zips them. The viewer takes them dropped, opened or given to its server.

## [2.24.0] - 2026-11-08

With `isard-react-native` and `isard-map` (Python) 2.24.0.

### Performance

- Vector tiles out of view kept on the GPU, not drawn, and shown again without being cut nor uploaded when the view comes
  back to them (a zoom out and in again, a pan back): each zoom out of three levels and back uploaded the same tiles
  again, some 330 MB on the example 3D vector; now none. The map's memory budget unloads them, the least recently
  shown first.
- The WebGL2 fallback: wgpu's GL backend sets a texture's mip levels only when they change (vendored wgpu-hal), not at
  each binding: two GL calls a texture bound gone. With the tiles kept, the fallback's CPU a frame while zooming on 3D
  vector falls from 16 ms to 4 ms, turning and tilting from 9 ms to 2 ms (Apple M5, Chrome).

### Added

- `isard/three`: `addThreeLayer(map, { scene, anchor })` draws a three.js scene in the map, laid out in metres around
  an anchor, its camera the map's, hidden by the relief and the 3D layers standing before it: through three's
  `WebGPURenderer` on the map's device, through its `WebGLRenderer` on the WebGL2 fallback (and with
  `renderer: 'webgl'`, for GLSL materials); `raycast(point)` the objects under a screen point (#317).
- Custom layers on the WebGL2 fallback: `renderCanvas(frame)` draws with the page's own WebGL into a canvas the map
  copies and lays at the layer's place, its depth packed beside its color tested against the scene's in the `'3d'`
  mode (on WebGPU too, without `render`).
- `bun run bench` keeps its frames in a window behind another (Chrome slowed them, the frames per second with).

### Changed

- A tile's request (raster or vector) is given up when its server has not answered after 10 s, no longer 30 s: its tile
  asked again sooner rather than missing for half a minute (a connection left unanswered now and then on the
  benchmark's runs). Once answered, its body has 2 minutes: on a slow link it comes slowly, not never.

### Fixed

- On a slow link (Chrome's Slow 3G), the relief and its orthophotos never finished loading: each tile's request took
  longer than the timeout, given up and asked again forever. The timeout now waits for the server's answer only, and
  requests given up as hung halve a source's requests at once, as a server's 429 does.
- `CustomLayerInterface`: `render` optional beside `renderCanvas`; `onAdd` and `onRemove` get `undefined` for the
  device when the layer draws through `renderCanvas`. The example three.js in the map through `isard/three`, drawn on
  the WebGL2 fallback, its objects named on a click.

## [2.23.0] - 2026-11-08

With `isard-react-native` and `isard-map` (Python) 2.23.0.

### Added

- `bun run profile --renderer=webgl2`: the frames through the WebGL2 fallback, and its WebGL calls a frame.
- Coming from iTowns (the guide): its views, sources and layers in isard's calls, what isard does not do yet.
- Develop: a layer from end to end, from the API to the engine and its WGSL, and how a change is checked.
- `bun run port --browser=firefox`: the examples in Firefox, WebGPU on then off (Firefox's own WebGL, the fallback's
  on Linux), and the renderer each map took.
- `bun run bench`: isard through its WebGL2 fallback too, beside iTowns (both on WebGL2).

### Changed

- The wheel's zoom eased in time, not by frames: it settled in some 150 ms at 60 frames a second and slowed down with
  the frames on a heavy scene (twice as long at 30), the map felt heavy; now the same 150 ms whatever the frame rate.
- The engine described as WebGPU first (WebGL2 where a browser has none) in the package's description and the site's.

### Performance

- The WebGL2 fallback: wgpu's GL backend binds a texture, a sampler, a vertex attribute array or its divisor again only
  when it changes (`vendor/wgpu-hal`, patched until wgpu takes it). A dense scene made some 26,000 `texParameteri` and
  23,000 texture and sampler bindings a frame (each tile setting its groups again); its GL state calls are halved, the
  main thread's time panning a third lighter (globe-ign 8.3 → 5.2 ms, vector-3d 13.9 → 10.1 ms, Chrome, M5).
- Models too small to see left out: an instance whose model would be under 2 pixels across (a tree on the horizon, the
  city's trees zoomed out) is not drawn, nor cast into the sun's shadow map under one of its texels.

### Fixed

- Videos in Firefox through WebGPU (`addVideo`): Firefox's WebGPU copies no video (`copyExternalImageToTexture` takes
  images, bitmaps and canvases), and the map stopped at the first frame (`unreachable`), the examples A video in the
  scene and A drone's video among others. Where a device refuses a video, each frame is drawn into a canvas first.
- Lines of sight measured on the relief as it stands: `measure()` answered from the relief loaded at that moment
  (coarse, or not there off screen), so that the same line was seen at one load and hidden at the next. The relief
  along a line drawn (`addLineOfSight`) is now loaded for it wherever the view is, as round a viewshed's observers,
  and `measure()` answers once the map has loaded it.
- A server limiting its requests (HTTP 429, 503: the Géoplateforme's relief under load): each tile retried three times
  in a second, adding to the load, and the map waited on tiles cooling down. A source now halves its requests in
  flight and pauses a second at each refusal, and takes one more at each tile it is served, up to the map's limit.

## [2.22.2] - 2026-11-07

With `isard-react-native` and `isard-map` (Python) 2.22.2.

### Fixed

- A video or a photo thrown from a camera off screen (`addVideo`, `addProjectedImage`): the relief round the camera was
  the view's, coarse or not loaded there, so that the camera stood at the coarse height (157 m too low on the Croix de
  Chamrousse, the image laid off its place) and saw past the slopes round it. The relief within its range is now
  loaded for it, finer near it, as for a viewshed's observers (2.22.1), and drawn in its depth.

## [2.22.1] - 2026-11-07

With `isard-react-native` and `isard-map` (Python) 2.22.1.

### Fixed

- A viewshed's observer off screen (a radar's coverage seen from afar): the relief round it was the view's, coarse or
  not loaded there (drawn flat), so that its cube saw past the rock round it, or not past a coarse hill. The relief
  within the observers' ranges is now loaded for them, finer near them (`geo::viewshed::relief_tiles`), and drawn in
  their cubes where the view's is coarser or missing; the observer stands on it. The extrusions, 3D Tiles and models
  still hide only as the map loaded them for its view.

## [2.22.0] - 2026-11-07

With `isard-react-native` and `isard-map` (Python) 2.22.0.

### Performance

- Models culled (`addModels`): the instances the camera can show drawn, and those in the sun's shadow map cast into it,
  each view's picked at each frame they or the view change; the others left out (the picking still sees them all).
  10 000 trucks along paths (the example Models along paths, a Mac, WebGPU): from 33 to 120 fps while the camera
  moves, their GPU time from 15.5 to 3.4 ms a frame, their shadows' from 14.1 to 2.2 ms; 0.5 ms more on the CPU.

### Changed

- The example A drone's video: Esri's sample video for Full Motion Video, a drone following a truck on the
  Interstate 25 south of Cheyenne (148 s in colour, five KLV packets a second), in place of the MISB's Night Flight IR
  (an infrared video at night, a packet every few seconds); over the NAIP's aerial photography, the map following the
  frame's center from the drone's side as the video plays (`video.klv`), where the platform allows it.
- The example Models along paths: a thousand trucks through the whole 8th arrondissement (OpenStreetMap's streets,
  ODbL, and round the Étoile), each on its own loop from a junction anywhere in it, in place of twenty near the arch;
  the shortest drive back found with a binary heap (all the loops in a few tens of milliseconds).
- The example A radar's coverage: an aircraft (Cesium's) flies up the Grésivaudan and back at the altitude shown, the
  camera looking up the valley; the radar on the Croix de Chamrousse's summit, where it stood 25 m under it, 200 m to
  the south (its view north was hidden by the summit itself, but where the relief under it was not drawn yet).

## [2.21.0] - 2026-11-07

With `isard-react-native` and `isard-map` (Python) 2.21.0.

### Added

- A drone's video (#278): `addVideo({ video, klv })` throws each frame from the camera it was taken from, as the
  video's KLV metadata (MISB ST 0601) says, following the video's time. `parseKlv` reads the packets from an MPEG-TS
  stream (timed by their PES time stamps, else by the video's last frame before them) or from packets alone (timed by
  their Precision Time Stamp); `klvCamera` and `klvCameraAt` give a packet's camera, aimed at its frame's center on the
  relief, and the camera at a video's time. A projector's camera at an altitude above sea level
  (`altitudeReference: 'sea'`). The example A drone's video, an extract of the MISB's sample Night Flight IR.

### Changed

- The example Models along paths: the milk trucks drive loops of a few blocks round the Étoile along OpenStreetMap's
  streets (ODbL, one-way streets kept), each from a junction near the arch through a few stretches at random and the
  shortest drive back, on the right of the street, instead of going round the Place Charles-de-Gaulle; a truck clicked
  is followed by the camera, as before.

## [2.20.0] - 2026-11-06

With `isard-react-native` and `isard-map` (Python) 2.20.0.

### Added

- Coverage at an altitude (#264): `setViewshed({ …, altitude })` tints where a point at that altitude (metres, as the
  relief's) is seen from the observers, in place of the scene: a radar's coverage of aircraft, within its range, its
  fields of view and its elevations (`tilt`, `verticalFov`). The camera's ray is met with the plane, or on the globe the
  sphere, of that altitude, and compared there with the observers' depths of the scene. The example A radar's coverage,
  over the valley of Grenoble.
- `?renderer=webgl2` (or `webgpu`) in an example's address: its maps drawn through that renderer, to compare the WebGL2
  fallback with WebGPU where one misbehaves (#288).
- A diagnostics page (`examples/diagnostics`, #288): the browser, its GPU adapter (vendor, architecture, limits,
  features), the orthophotos under PLAN IGN's vectors through WebGPU or the WebGL2 fallback, with the workers or not;
  the renderer taken, the frames a second, the tiles loading, the GPU's errors; a report to copy. To compare browsers
  and machines (Firefox).

### Fixed

- The WebGL2 fallback in Firefox (#288): raster tiles missing, or drawn in another tile's place (after a zoom out and
  back), a second map's (Globe IGN's minimap) blank. `wgpu` left the layout of the last texture written from a buffer
  to the context and Firefox applied it to the images copied next, refusing them; each image's layout is set before
  its copy.
- A viewshed's observers stand on the relief as drawn (measured once, and again as finer tiles arrive), not its copy:
  the copy averages its cells, and an observer on a sharp summit stood inside the rock, seeing nothing.

## [2.19.0] - 2026-11-06

With `isard-react-native` and `isard-map` (Python) 2.19.0.

### Fixed

- 3D Tiles colored by their features (#249): a tile is colored in the frame it is first drawn in, whatever the count of
  new tiles, and the tiles drawn under their loading children are colored too (they were skipped in a frame with tiles
  left to recolor): never a frame in the layer's color as the tiles refine. Only a theme changed spreads its
  recoloring over a few frames.
- Videos and photos in the scene across a lost GPU: each lets go of the engine before it is freed and is attached
  again to the next one (their frame loop and the map's recovery threw on the freed engine, `destroy()` too).
- A model layer's animation stops with its map (`destroy()`), not only with `remove()`.
- Lines of sight drawn let the map rest: a frame is asked for only when a measure changes; a line under a centimetre
  is answered at once (it asked for frames for ever).
- A projected image's texture is made again when its size or kind changes (a stream changing its resolution was
  cropped).
- `Tiles3dLayer.bounds()` stops once the layer is removed; a SOG zip entry's end is checked (a size read from the file
  could wrap on wasm32).

### Added

- Lines of sight (#264): `map.lineOfSight({ from, to })` measures whether a point sees another (ends at their heights
  over the surfaces drawn under them): `visible`, the first `obstacle` in the way (where, its height, its distance),
  the ends' altitudes and the relief's profile under the line; `map.addLineOfSight` draws one, green up to what stands
  in the way and red past it, faint behind the scene, measured again as the tiles arrive (`measure`, `setEnds`,
  `remove`). The engine draws the solid scene's depth from the first point through a narrow view at the second, in
  the probes of `surfaceAt` (`lineOfSight`, `setSightLines`; `geo::sight`). The example Lines of sight: from the
  Aiguille du Midi, in its five versions.
- The clock's steps: `play({ steps, hold })` (and `setClock`, `TimeControl`) runs the map's time through irregular
  dates, each held `hold` milliseconds of the page (default 1500), in place of running at a speed; the time control's
  slider a notch a step. The example A map in time steps through its orthophotos' periods: at two years a second, 25
  years without a photo of the place came before six periods rushing past in the last twelve seconds.

- The example Models along paths over a 3D vector map (OpenFreeMap's Liberty style as geometry: the buildings raised,
  the arch among them, the trees, lamps and street names) in place of the orthophoto.
- The example Bâtiments 3D by an attribute: the IGN's buildings colored by their use, height or age, recolored at run
  time. `bun run feature-colors` checks it frame by frame (its layer in magenta, none shown while moving, recoloring
  and still), on WebGPU and the WebGL2 fallback.

### Changed

- The Rust code read again for any developer: steps grouped, long functions split into named ones, names that say what
  things are, repeated constants named, duplicates written once, stale comments fixed; behaviour unchanged (the visual
  tests the same). One perspective view helper (`View::looking`), the projected images' copy in its own module.

## [2.18.0] - 2026-11-06

With `isard-react-native` and `isard-map` (Python) 2.18.0.

### Added

- Photos thrown onto the scene (#187): `map.addProjectedImage({ image, camera })` throws a photo (a URL, an image of
  the page, a file, an image bitmap) onto the scene from the camera that took it, as a video from a camera: on the
  relief, the 3D Tiles, the extrusions and the models it sees, hidden where it does not see. Read into an image bitmap
  (its EXIF orientation applied, 8192 pixels a side at most); the engine makes a still image's mipmaps
  (`setProjectorImage` with an image bitmap) and samples them trilinearly. `setCamera`, `setOpacity`, `remove`. The
  guide's section Photos and the example A photo thrown onto the scene: a Panoramax photo of the Hôtel de Ville of
  Paris on the BD TOPO's buildings, in its five versions.

- `Tiles3dLayer.bounds()`: the box of its root tile once its tileset is read (`tiles3dBounds` in the engine, about the
  root's bounding sphere), as `fitBounds` takes it. The example 3D Tiles shows a tileset of any URL (its form, or
  `?url=` in its address), framed once read: production tilesets checked in a link.
- A video on a quad in space (#192): `map.addVideo({ video, corners })` lays a video on four corners (a screen, a
  billboard, a façade: longitude, latitude and metres above the ground under its middle each), drawn with the scene
  and hidden behind what stands before it, its image in perspective on a quad that is not a parallelogram (projective
  coordinates). `Video.setCorners`; `setCamera` and `setCorners` move a video from a camera to a quad and back. The
  example A video in the scene: a screen standing in the square.

## [2.17.0] - 2026-11-06

With `isard-react-native` and `isard-map` (Python) 2.17.0.

### Added

- A video in the scene (#192): `map.addVideo({ video, camera })` throws a video (a URL, or a video element of the page:
  a file, an HLS or WebRTC stream) onto the scene from the camera that filmed it (its place and height, direction,
  tilt and roll, angles of view, range): on the relief, the 3D Tiles, the extrusions and the models it sees, hidden
  where it does not see. The engine draws the solid scene's depth from the camera (`addProjector`) and lays the
  video's colors over the pixels that view sees, in a pass over the screen; the frames are copied as they come
  (`requestVideoFrameCallback`). `setCamera`, `setOpacity`, `remove`; the GPU's time of it in `map.report()`
  (`projectors`). The guide's page Videos in the scene and the example A video in the scene: MDN's sample video on the
  Hôtel de Ville of Paris from its square, in its five versions.

- glTF models' animations (#181): `addModels({ animation: { clip, speed, clock } })` plays a clip of the file (by its
  name, else its first), at the page's time or the map's (`clock`: with the clock, wheels turning as fast as the
  instances go along their paths), and `ModelLayer.setAnimation` changes it. Its nodes moved (translations, rotations,
  scales; step, linear and cubic spline keys) and its skins bending its meshes, on the GPU: the decoding workers keep
  the nodes as a tree and bind each vertex to its skin's joints (or its node), the engine poses a palette of matrices
  at the clip's time and the vertex shader moves the vertices, the skinned pipelines made with the first animated
  model. Up to 256 joints and animated nodes a model; morph targets stay at rest; without workers, the models at rest.
  In the framework bindings, `animation` changes the layer without making it anew. The example Models along paths:
  the trucks' wheels turning, people walking round the Arc de Triomphe.

## [2.16.0] - 2026-11-06

With `isard-react-native` and `isard-map` (Python) 2.16.0.

### Added

- Models along paths (#181): an instance with a `path` (its points and their times) moves along it at the map's time,
  its heading the path's bearing (plus its own), turned smoothly at its points; the engine keeps the paths and places
  the instances at each change of the time (`setModelTime`, one call a frame while the clock runs). `ModelLayer.position`
  gives where an instance stands now: a camera following it. The example Models along paths: milk trucks going round
  the Place Charles-de-Gaulle, in its five versions.
- A time for the map (#180): a clock (`setTime`, `getTime`, `play({ speed, range, loop })`, `pause`, `setClock`, the
  `time` option and the `'time'` event) and its control (`TimeControl`: the time, play and pause, a slider over the
  range), and layers following it: a raster of a series (`RasterOptions.time`: `{time}` in its URL the latest of its
  times at or before the map's, its tiles of the time before drawn until replaced in place, without a hole), the
  features of lines, fills, circles and extrusions and those of 3D Tiles by the dates of their properties
  (`time: { start, end }`, a mask sent only when it changes; the 3D Tiles' features out of the frame, the shadows and
  the picking), the winds' hours (`FlowOptions.clock`) and the sun (`setSun({ clock: true })`). In React, `onTime` and
  the `time` prop. The guide's page Time and the example A map in time: the IGN's orthophotos through the decades
  over Marne-la-Vallée, in its five versions.

### Changed

- A raster's mask (`RasterOptions.mask`) joins its polygons: those that overlap are kept, their union, rather than
  their overlap left out as their rings counted even-odd together did; each polygon's holes still left out. The
  engines' `setRasterMask` takes the rings of each polygon.

### Fixed

- `addTiles3d({ featureColor })` colors the features from the start: the option was left out at creation (only
  `setStyle` took it).

## [2.15.0] - 2026-11-05

With `isard-react-native` and `isard-map` (Python) 2.15.0.

### Added

- A raster within an area (#190): `addRaster({ mask: { polygons, outside } })` shows a raster layer within polygons
  only, or outside them (GeoJSON geometries or features, their rings even-odd), and `RasterLayer.setMask` changes it.
  The cut is made once a tile, in the layer's pool on the GPU (the rings counted in a stencil): sharp to the tiles'
  pixels, the same on the ground, on the stand-ins of loading tiles and on the 3D layers the raster is draped on,
  nothing more per frame; the tiles it leaves out are not fetched. In the framework bindings, `mask` changes the
  layer without making it anew. The example A raster within an area: the coastal chart of the SHOM and the IGN at sea,
  the orthophotos on land around Saint-Malo, in its five versions.
- `bun run perf --renderer=webgl2`, the examples on the WebGL2 fallback (WebGPU hidden from the page, as
  `bun run port`); `bun run perf --report`, a `map.report()` recorded during the drag: what it costs, the last third
  (the GPU timed) apart, its limit.

### Changed

- earcut 0.4.12 (the polygons' holes bridged through an index of chunks: faster on polygons of many holes) and glam
  0.34.2 in the engines; maplibre-gl 6.16, three.js 0.187 and Biome 2.6.4 among the tools and the benchmark.

### Fixed

- The GPU's time of a layer (`map.report()`, `gpuTimings`) counts its passes off the frame too: the Gaussian splats'
  projection and their own target, the point clouds' EDL, the heat map of a network. A scene of splats was read as
  under a millisecond of GPU, its frames held back by "something else".

## [2.14.0] - 2026-11-04

With `isard-react-native` and `isard-map` (Python) 2.14.0.

### Added

- `map.report({ seconds })` (#191): where a map spends its time, recorded for a few seconds: its frames (their
  intervals, the engine's time on the main thread, those drawn while nothing changed), the GPU's time by layer, the
  main thread's long tasks, the requests of the page and of its workers by server (durations, bytes, failures, WMS),
  the layers' counters and GPU memory, what holds the map back (`limit`: the GPU, the main thread, the network,
  something else) and the causes of slowness found, each with what to do about it (a WMS to serve
  as WMTS, 3D Tiles without coarse levels, frames asked for in a loop, a slow server…); `JSON.stringify` gives it
  whole for an issue. Nothing costs outside a report. The example Performance report, in its five versions.

### Changed

- The engines published time the frames' parts on the GPU (`setGpuTiming`, `gpuTimings`, read by `map.report()` and
  `bun run profile`) where WebGPU has `timestamp-query`: no longer a `PROFILE=1` build only, which now keeps the
  functions' names alone.

## [2.13.1] - 2026-11-04

With `isard-react-native` and `isard-map` (Python) 2.13.1.

### Added

- The benchmark's 3D scenes against iTowns (#178): Bâtiments 3D colored by their height, a COPC file of the LiDAR HD
  over the relief, the relief under the orthophotos, beside the Lille photomesh (`/bench/?scenario=`); the time to the
  first image, JavaScript and WebAssembly in every worker, the GPU memory each engine allocates;
  `bun run bench <scene>` plays a scene from the command line, the bytes downloaded in each phase too. The results in
  the Performance guide.
- The example A square of Paris in splats: 10 million Gaussian splats cut into 3D Tiles with levels of detail by
  `bun run splats:tiles`, served from isard-data (CC BY 4.0), in its five versions.
- The examples' diagrams name what each card runs, for the developers: the Rust crate and the file each module is
  built into (`isard-tiles3d · isard_tiles3d_bg.wasm`), the workers' scripts, under the plain words.

### Changed

- A layer of Gaussian splats keeps to 3 million a frame (was 1 million): the levels of detail of a capture of
  millions no longer stopped coarse a few hundred metres away, still 60 frames a second on an Apple M5.
- `splat-tiles` gives each level of detail four times the geometric error (eight of its merged cells), and the root
  one past any view's: tiles refined as soon as their blur shows. The example A square of Paris in splats reconverted
  (isard-data v2) and opened from above, as the drone filmed it: seen low, the space between the camera and the
  street is full of the capture's floaters (splats no photo constrained).

## [2.13.0] - 2026-11-04

With `isard-react-native` and `isard-map` (Python) 2.13.0.

### Added

- Gaussian splats of a file of their own: `map.addSplats({ url, position, heading, scale, up })` places a SOG file
  (version 2, PlayCanvas's compressed splats) on the globe and draws it as the splats of 3D Tiles are; read in the
  decoding workers by a module of its own (`isard_sog_bg.wasm`, loaded with the first SOG file only), its far
  background apart from the scene.
- `bun run splats:tiles scene.sog out/ --position … --scale … --up …` (`splat-tiles`): a capture of millions of
  splats cut into 3D Tiles with levels of detail, its splats merged cell by cell for the coarse levels, compressed in
  SPZ; 10 million splats draw at 60 frames a second on an Apple M5, against 5 for the whole file.

### Changed

- Gaussian splats on WebGPU sorted on the GPU (a counting sort of their depths in a compute pass, any count) and drawn
  into a target of their own, single-sampled, laid over the frame: about four times less GPU time (the example
  Gaussian splats from 15–20 ms a frame to 6–8 on an Apple M5). A layer of splats keeps to a million a frame, its
  tiles refined less past it.

### Fixed

- A 3D Tiles layer given a relative URL (`./tileset.json`) found its tiles: their URIs were resolved against the
  decoding workers' address instead of the page's.

### Added

- Each example's page of the documentation says whether it needs another library than isard (web-ifc, Draco,
  three.js), and shows in plain words what it does, what runs in the page and in the background, and where its data
  comes from; `bun run docs:calls` makes them, each example opened in Chrome (`docs/examples/calls.json`).

## [2.12.1] - 2026-11-04

With `isard-react-native` and `isard-map` (Python) 2.12.1.

### Changed

- Gaussian splats smoother again: on WebGPU a compute pass projects each splat once a frame, in the order drawn,
  instead of at each corner of its quad (the WebGL2 fallback as before); while the camera moves, a layer of splats is
  refined to twice its `maxScreenSpaceError`, about half as many splats, its full detail back once the camera stops.
  The example Gaussian splats needs about half the GPU time in motion (Apple M5: 27 → 15 ms panning, 32 → 17
  turning).

## [2.12.0] - 2026-11-03

With `isard-react-native` and `isard-map` (Python) 2.12.0.

### Fixed

- A survey cut in tiles keeps its files open as the camera goes to and fro: a file open stays rather than give its
  place to another hardly nearer (its distance counts half), instead of being closed and its hierarchy fetched again.
- Gaussian splats smoother: each tile's splats sorted on as many bins as they are (not 65 536 each time), again only
  when the view turns by more than a degree, half a million a frame at most (the nearest tiles first); their quads to
  √8 standard deviations. On an integrated GPU, the example Gaussian splats turns at 30 fps instead of 18 (16 ms of
  CPU a frame down to 3).

### Added

- Gaussian splats in 3D Tiles (#186): `addTiles3d` reads glTF `KHR_gaussian_splatting`, its splats in accessors or
  compressed in SPZ (`KHR_gaussian_splatting_compression_spz_2`, versions 2 and 3), inflated and decoded in the
  workers; each splat projected as an ellipse from its 3D covariance, each tile's splats sorted back to front as the
  view turns and blended over the scene, on WebGPU and the WebGL2 fallback; `stats().splats`. The example Gaussian
  splats, a grain elevator of 2.8 million splats, in its five versions. The colors of degree 0 only.
- A relief of several sources (#179): `terrain: { sources }` composes reliefs in order, each laid over those before it
  where it has altitudes, within its `bounds` and `mask` (a GeoJSON polygon); `mode: 'add'` or `'subtract'` raises or
  lowers them (a constant `height`: a pit dug, earthworks). Composed in the tiles of the relief: the layers on it and
  `elevationAt` follow the composed surface. The example A relief of several sources, the IGN's model over the Terrain
  Tiles at the Mont Blanc, in its five versions.

### Changed

- The example LiDAR HD over France chooses the model shaded from the whole country: the surface (MNS), the ground
  (MNT) or the heights (MNH), in its five versions.
- The examples' groups split: Basemaps (the Moon and Mars with them), Relief and rasters, 3D Tiles and Point clouds
  apart; Buildings in 3D city. The examples' page of the documentation lists every example, as the README.

## [2.11.0] - 2026-11-03

With `isard-react-native` and `isard-map` (Python) 2.11.0.

### Added

- Virtual point clouds (#183): `addPointCloud({ url: 'survey.vpc' })` reads a VPC (a STAC ItemCollection of COPC
  files, as PDAL wrench and QGIS write it) and opens its files in view as `files` does, from zoom 0 unless `minZoom`;
  `vpcFiles(vpc)` gives those `files` from its URL or from the VPC itself. The example A virtual point cloud, four
  tiles of LiDAR HD in the heart of Paris, in its five versions.
- Cloud-Optimized GeoTIFF (#184): `addRaster({ url: '….tif' })` and `terrain: { url: '….tif' }` read a COG by range
  requests, without a tile server: its head once, then the tiles of the overview of each Mercator tile's pixel size,
  decoded and reprojected in the map's workers from its CRS (its GeoTIFF keys, or `crs`). Deflate, LZW, JPEG, WebP or
  none, their predictors; bytes, integers and floats; TIFF and BigTIFF. RGB as it is, its no-data transparent; one
  sample colored by `ramp` (by default grey over the values of its coarsest overview); the relief from its first
  sample. The example Cloud-Optimized GeoTIFF, Sentinel-2 over the Copernicus DEM at the Mont Blanc, in its five
  versions.

## [2.10.0] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.10.0.

### Added

- `isard/element`: the map as an HTML element, `<isard-map>` (`defineIsardMap(tag)`), for a plain page, Angular, Vue
  or Svelte: its options as attributes (`center`, `zoom`, `pitch`, `bearing`, `basemap`, `terrain`, `projection`…),
  taken again when they change; `options` for the others; `map`, `ready` and `camera`; the map's events as DOM events,
  `isard-<event>` (`isard-load`, `isard-moveend`, `isard-click`…), the map listening only to those the page listens
  to. The map is created once the element is in the page, destroyed once it leaves it. The guide's page A web
  component (Angular, Vue).
- Every example in a fifth version, as a web component (`examples/element/<slug>`: its page with `<isard-map>`, its
  simple options as attributes, the TypeScript script awaiting the map from it), in its pages' Web component tabs and
  compared by the visual tests (`<slug>.element`).

### Fixed

- `LIDAR_HD_FOOTPRINTS` no longer leaves a patchwork of tinted tiles and blurred outlines close up: no layer stops at
  zoom 14 any more (a tilted view draws tiles of several levels, a layer shown at some only drew them as squares, and
  the coarser stood in for the finer); the outlines are drawn at every zoom, the fill fades out from zoom 8 to 11.

## [2.9.0] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.9.0.

### Added

- `LIDAR_HD_FOOTPRINTS`: the footprints of LiDAR HD as cartes.gouv.fr shows them, MapLibre styles for
  `map.vectorTiles({ style })`, one for each of its vector tiles: its survey blocks (`blocks`, filled and outlined
  down to zoom 14) and its tiles of a square kilometre (`tiles`, outlined from zoom 11 to 14). The example LiDAR HD
  over France shows them over the surface model, in its four versions.

## [2.8.1] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.8.1.

### Changed

- `lidarHdFiles` (the files of `lidarHd()`) reads the tiles of LiDAR HD in the vector tiles of their footprints, those
  cartes.gouv.fr shows (`IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit`, each with its COPC file's URL), in place of the WFS
  of their metadata: a few tiles of 50 KB at zoom 12 over the 4 km around the center, kept decoded, where the WFS
  answered each stop of the camera.

### Fixed

- Over steep relief the camera no longer shakes once a move ends, nor the tiles in view with it: the camera came down
  to the relief under its center a frame at a time, the center sliding along the view axis to where the relief
  differs, and went back and forth between two places; it now settles where the view axis meets the relief (the
  Mer de Glace zoomed in from LiDAR HD over France).

## [2.8.0] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.8.0.

### Added

- A point cloud of many COPC files, a survey cut in tiles (`files` in `addPointCloud`, with `minZoom` and
  `maxFiles`): the files over the view asked again each time the camera stops, those nearest the center opened, the
  others closed; the files open traversed as one (one point budget, one rate of requests, the heads a few at a time,
  the nearest first). `stats()` counts the `files` open.
- `lidarHd(options)`: the IGN's LiDAR HD over France as one point cloud, its tiles around the center opened as the
  camera moves (`lidarHdFiles`: the WFS of their metadata), from zoom 14, colored by class, Eye-Dome Lighting on
  (#204).
- `geoplateformeWmts` takes the Web Mercator matrix sets of some levels (`matrixSet: 'PM_0_18'`, the layers of LiDAR
  HD), their deepest level the layer's `maxZoom`.
- The example LiDAR HD over France: from the whole country to a roof, finer as you come down (the surface model of
  LiDAR HD shaded, then the points), in its four versions.

### Changed

- `PointCloudLayer.url` is undefined for a cloud of many files (`files`).

### Fixed

- A point cloud's tiles no longer blink as the camera turns: a node drawn stays drawn half a second once out of the
  selection, as a node at the edge of the point budget or of the view leaves it for a frame and comes back the next
  (seen on slow GPUs, LiDAR HD over the Mer de Glace).

## [2.7.1] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.7.1.

### Added

- The example Private sources: a private stream of the Géoplateforme read with an account, its `Authorization`
  header on every request to the private streams (`setRequestHeaders`), the communes of the Métropole Nice Côte
  d'Azur colored by their forest; in its four versions. The examples' section Search and the OGC APIs is Services and
  access. The guide says the Géoplateforme's private streams take the account or the token in `Authorization` (Basic
  or Bearer), the header a page of another origin may send.

## [2.7.0] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.7.0.

### Added

- `ogcSource(url)`: an OGC API - Tiles tileset as a MapLibre style's source of the kind its metadata says, vector
  or raster (a map tileset: `{ type: 'raster', tileSize, … }`, drawn under the vector layers by `tiles.raster()`):
  images and vector tiles of OGC APIs in one style.

### Changed

- `ogcVectorSource` is `ogcSource`, which gives a raster source too (a map tileset): rename the calls.
- The computers are expected to have WebGPU: the guide's page Weaker GPUs and phones says which browsers give it and
  how to turn Vulkan on in Chrome on Linux (without it, Chrome offers no WebGPU device and the map draws through its
  WebGL2 fallback).

## [2.6.1] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.6.1.

### Fixed

- On the WebGL2 fallback (a browser without WebGPU), the browser's console no longer fills with warnings
  (`READ-usage buffer was written, then fenced…`, then `too many errors`), and the frames no longer read back the
  scene's depth: the copy that `pickSurface` and the camera's grab and pivot read is taken once the camera stops, then
  every 500 ms at most while the scene changes, not at every frame (WebGPU too, the GPU's work less).
- The three.js example says when the browser has no WebGPU (custom layers are drawn through WebGPU only), rather than
  showing the map without its objects.
- The pages of the OGC API examples and of Find a building show their shared code too.

## [2.6.0] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.6.0.

### Added

- The OGC APIs (#177): `ogcFeatures(url, collection, { bbox, filter, crs, properties, count })` gives the features of
  an OGC API - Features collection as GeoJSON (a CQL2 filter, Part 3; another CRS, Part 2; the pages followed by their
  `next` links); `ogcTiles`, `ogcMapTiles` and `ogcVectorSource` read an OGC API - Tiles tileset in Web Mercator (or
  a list of them) into a raster layer's options or a vector style's source. `ogcFeatures` as a React source, and
  `ogc_features` in Python (a GeoDataFrame). The guide's OGC APIs page; the examples OGC API - Features and OGC API -
  Tiles, with Find a building, in a section of their own, Search and the OGC APIs.

### Changed

- Find a building finds the building at an address typed (the Géoplateforme's completion), anywhere in France.
- The section box example no longer has a slider turning a box (it turned neither a cylinder nor a prism): the box is
  turned by its handles.

## [2.5.0] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.5.0.

### Added

- Finding a feature and framing it (#176): `map.fitBounds(box, options)` frames a box on the ground or in space (its
  bottom and top altitudes: a building, a pipe underground), all of it within the canvas less the padding, at the pitch
  and bearing given; `tiles3d.refine(box)` loads the tiles meeting a box to their finest level, first, in view or not,
  resolved once they are there; `tiles3d.find(matches)` gives the first feature of the tiles drawn whose properties
  match; `map.geoidHeight([lon, lat])`. The example Find a building, in its four versions.
- `onGpuLost` on `<IsardMap>` (the `'gpulost'` event).

### Fixed

- The basemap workers' tessellation holds a third less memory on a dense city's tile (Paris by night at a phone's
  size: 35 MB a worker in place of 57): the raised sublayers extruded one after the other into the tile's arrays,
  reserved at once and grown by a quarter at most, no longer copied from one to the next nor doubled.
- The API page listed `map.camera`, `map.query` and `map.effects`, gone since the public API was made consistent.

## [2.4.2] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.4.2.

### Added

- `map.renderer` (`'webgpu'` or `'webgl2'`) and the `'gpulost'` event: `{ reason, message, losses, recovery }`; in
  `isard-react-native`, the view's `onError` hears it, and the examples' app too.

### Fixed

- A map whose WebGPU device is lost (an iPhone taking its memory back: Paris by night went black and stayed so) is made
  again lighter so as not to lose it again: the low quality and half the GPU memory budget at the first loss, the WebGL2
  fallback at the next one, or when WebGPU gives no new device.

## [2.4.1] - 2026-11-02

With `isard-react-native` and `isard-map` (Python) 2.4.1.

### Changed

- `<IsardMapView>`'s `onReady` gets the view's handle, the object its ref gives (`onReady={(view) => …}`): what the app
  adds once by isard's API, or reads in the page, goes there in place of an effect, called again if the page loads
  again. A callback without an argument goes on working. React Native's examples write no `useEffect` any more: their
  layers added in `onReady`, the map changed where the app's state changes, the phone's position watched by a hook of
  their own (`useLocation`)

### Fixed

- The documentation site built again: the React page _Loading data_ had double braces in its text, read by VitePress
  as an expression

## [2.4.0] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.4.0.

### Added

- In React, what a component loads is declared, no effect to write: `useSource(source)` gives what a source loads
  (`geojson(url)`, `gpx(url)`, `wfs(typeName, box)`, `collada(url)`, `windGrids(url)`, or `source(key, load)` of your
  own), again only when the source changes, given up when the component goes; `useLoaded(key, load, { dispose })` for
  anything else. `<Ifc url>` reads an IFC file and shows its storeys as they are meshed (`hidden`, `upTo`, `onLoad`,
  `onLayer`); `<Panoramas>`, `<Photo>`, `<FirstPerson>` at street level; `<StreetWind wind>` under a `<VectorTiles>`;
  `useFrame` at each frame, `useMapRedraw` for an overlay of your own. The React examples write no `useEffect`: their
  data, models and panoramas loaded by these

## [2.3.0] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.3.0.

### Changed

- The section box is a clipping volume, a box, a cylinder or a prism standing on a polygon:
  `map.setClipVolume({ shape, … })` in place of `setClipBox`, `getClipVolume()`, the `'clipvolume'` event, in React
  `<ClipVolume>` and `onClipVolume`. A box's size is its `width`, `length` and `height` (`size` gone)

### Added

- A cylinder (`shape: 'cylinder'`, its `position` and `radius`) and a prism on a polygon (`shape: 'polygon'`, 3 to 16
  vertices) cut the 3D layers as the box does; their handles: a cylinder's rim, a polygon's vertices dragged on the
  ground, the top, the bottom and the middle of each. The example A section box chooses its shape, on the KIT's
  FZK-Haus (a house of two storeys, set on its plot in Karlsruhe) in place of buildingSMART's test scene

## [2.2.2] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.2.2.

### Fixed

- The section box's handles let go when the button is released, even where the browser lets the pointer's capture go
  (Safari): the box no longer went on following the pointer
- The models' translucent faces (an IFC window's glass, a glTF material's color with alpha under 1) drawn after the
  others, their depth not written, casting no shadow: they no longer hid what stands behind them in squares nor
  streaked between their two faces

### Added

- `JsObject.value(then=fn)` in `isard-map`: an object of the page as plain data (`model.get("place").value(then=…)`)
- The example A section box in Python and React Native, its IFC files read in the page and given to the map as
  handles; standing inside (`setFirstPerson`), the eye looks all around, up to the sky; the building's garden and the
  terrain around it its ground

## [2.2.1] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.2.1.

### Changed

- The section box cuts what lies inside it by default, all around it staying (`cut: 'inside'`); `cut: 'outside'` for
  a BIM viewer's section box. The example A section box takes the roof and the top of the walls away
- The section box's handle that moves it at its middle: under its foot it hid the bottom face's

## [2.2.0] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.2.0.

### Added

- A section box: `map.setClipBox({ position, altitude, size, heading, cut, sectionColor, handles })` cuts the 3D
  layers (models, 3D Tiles, extrusions, point clouds) by a box, what lies outside it (a BIM viewer's section box) or
  inside it (a cutaway), in the frame, the sun's shadows and the picking alike; the faces the cut opens filled, as a
  section on a plan. Its handles (`handles: true`) size it by its faces and move it by its foot, each change told by
  the `'clipbox'` event; `getClipBox()`. In React, `<ClipBox>` (`onChange`) and `onClipBox`. The example
  [A section box](https://ignf.github.io/isard/examples/section-box) on buildingSMART's sample building

## [2.1.3] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.1.3.

### Changed

- The basemap workers' decoded vector tiles lighter again: each layer's features' properties kept as indices into its
  keys and values, a feature's properties' object made as they are read and kept until the worker's task ends (a tile
  of Paris's middle some 3.5 MB of a worker's heap against 4.2, decoded in 4.6 ms against 5.4)

## [2.1.2] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.1.2.

### Changed

- `isard-map` asks for Python 3.11 or later (3.10 at its end of life since October 2026): its development tools'
  Tornado at 6.6, past three advisories that 3.10 had no fix for
- The basemap workers' decoded vector tiles lighter: each layer's coordinates in one buffer, a feature's point lists
  views of it made as they are read (a tile of Paris's middle some 5 MB of a worker's heap against 14), and the tiles
  the workers keep counted in megabytes (`quality`: 192, 64, 32) rather than in tiles. Paris by night at a phone's
  size: its basemap workers' memory from 103 to 38 MB (Chrome), its page from some 540 to 420 MB (iOS's simulator);
  the frames as before

## [2.1.1] - 2026-11-01

With `isard-react-native` and `isard-map` (Python) 2.1.1.

### Changed

- The vector tiles in the map's GPU memory budget (`memory`) and in `map.memory()`: their buffers and tables, the
  other layers' tiles unloaded first (they are those of the view)

### Fixed

- The examples' app (`apps/mobile`) on a phone: the maps tilted no more than 65° (`maxPitch`; Paris by night, at 70°,
  closed by iOS for its memory), and a page iOS closes loaded again at `quality: 'low'` tilted no more than 60° before
  saying it is too heavy

## [2.1.0] - 2026-10-31

With `isard-react-native` and `isard-map` (Python) 2.1.0.

### Added

- Rasters draped on extrusions and on a vector basemap's buildings: `drape: { raster, faces, opacity }` in
  `addExtrusions`, `vectorTiles().vectors()` and `vectorTiles().extrusions()` (or `setDrape`) lays a raster layer on
  the roofs, or every face, as on 3D Tiles: an ortho on the city, a solar potential on the roofs. In React,
  `<Geometry drape>` and `<Layer type="extrusions" drape>`. The An ortho on the city's roofs example (TypeScript,
  React, Python, React Native).
- Rasters draped on glTF models: `drape` in `addModels` (or `setDrape`), on the faces looking up or every face, read
  over the instances' footprint; in React, `<Layer type="models" drape>`. The A BIM building example drapes the
  orthophotos on its building by buttons (TypeScript, React, Python, React Native).
- A GPU memory budget for the map: `memory` (megabytes; `'auto'`, the default, 256 on a touch screen and 1024
  elsewhere) shared by the 3D Tiles' meshes, the point clouds' nodes and the rasters' pools; past it the tiles drawn
  least recently are unloaded, whichever their layer. `map.memory()` says what each layer holds.
- `bun run port` loads isard from the local build where a page loads it from jsDelivr (the React Native examples), as
  the visual tests do.

### Changed

- `Tiles3dDrape` is `Drape`: the same raster draped on 3D Tiles, extrusions, a basemap's buildings and models.
- A 3D Tiles layer no longer keeps 512 MB of meshes of its own, nor a point cloud twice its point budget's vertices:
  they share the map's `memory`, as the rasters' pools do.

### Fixed

- The map is made again when its WebGPU device is lost (a phone taking its memory back, a driver reset, the GPU process
  gone), as it was on a WebGL2 context lost: a new device asked for at once, its layers in their order with the same
  handles, custom layers' `onAdd` again. A lost device left the map still.

## [2.0.0] - 2026-10-30

With `isard-react-native` and `isard-map` (Python) 2.0.0: the three now share their version.

The engine on WebGPU (#146), with breaking changes. From 1.x:

- `await` the answers of `map.pick` and `map.pickFeature` (a Promise now).
- Remove the options `tiles3d`, `wasmUrl` and `coreWasmUrl`; give the engine's files, if you serve them yourself, with
  `webgpuWasmUrl` and `webgl2WasmUrl`.
- Serve the new files (`isard_webgpu_bg.wasm`, `isard_webgl2_bg.wasm`, `isard_tiles3d_bg.wasm`) in place of
  `isard_bg.wasm` and `isard_core_bg.wasm` (`isard/vite` copies them).
- Rewrite custom layers for WebGPU: `onAdd(device, map)`, `render(device, frame)`, `onRemove(device, map)`, drawing
  into `frame.color` (and `frame.depth`); see the guide's Custom layers page.
- `map.surfaceAt` may answer undefined at first: the height is measured a frame or two later.

### Added

- Profiling: `bun run profile` plays camera moves on a page (an example, or any page using isard) and gives per move the
  frames, the draw calls and state changes a frame, the engine's CPU time and its GPU time, in all and by layer.
  `map.setGpuTiming(true)` and `map.gpuTimings()` time a frame's parts on the GPU with an engine built to profile
  (`PROFILE=1 bun run build`: timer queries, the functions' names kept); the engines published are unchanged.

### Changed

- The engine on wgpu (#146): the map draws through WebGPU, or through wgpu's WebGL2 fallback where a browser has no
  WebGPU (`isard_webgpu_bg.wasm`, `isard_webgl2_bg.wasm`, the 3D Tiles module `isard_tiles3d_bg.wasm` for the workers),
  in place of the WebGL2 engine (`isard_bg.wasm`, `isard_core_bg.wasm` gone, from the package's files and exports and
  from `isard/vite` too). Its shaders in WGSL; the same layers, passes and picking. Measured on a Mac: as fast or
  faster on every example (a region's network zooming out at 59 fps where the WebGL2 engine did 36).
- `map.pick` and `map.pickFeature` answer with a Promise, a frame or two later: the picking pass's pixels are read back
  once the GPU is done (WebGPU reads nothing back at once), the main thread no longer waiting for it (#146).
- One engine, 3D Tiles, models, point clouds and panoramas included from the start, through WebGPU or its WebGL2
  fallback (#146): the map no longer moves onto an engine with 3D Tiles for its first 3D layer. The options
  `tiles3d`, `wasmUrl` and `coreWasmUrl` are gone (`webgpuWasmUrl` and `webgl2WasmUrl` for the engine's files).
- Custom layers draw with WebGPU (#146): `onAdd(device, map)`, `render(device, frame)` and `onRemove(device, map)` get the
  map's `GPUDevice`; `render` draws into the layer's targets (`frame.color`, and `frame.depth` in the '3d' mode, the
  scene's depth to test against), laid over the frame at the layer's place; `frame.matrixAt` is in WebGPU's clip depth.
  On the WebGL2 fallback, custom layers are not drawn. The three.js example on three's WebGPU renderer.
- `map.surfaceAt` answers undefined until the position is measured: the scene is drawn looking down at it after a
  frame and read back a frame or two later, the answer kept and measured again every 250 ms at most (#146).
  `map.pickSurface` answers at once from the last copy of the scene's depth, a frame or two old, without waiting for the
  GPU.

### Fixed

- The trees and street furniture placed over a vector basemap are the same whether the relief under the view's center
  came before or after them (chosen from the camera's scale, not the ground's).

## [1.16.0] - 2026-10-29

With `isard-react-native` 0.5.0 and `isard-map` 0.5.0 (Python).

### Added

- Rasters draped on the 3D Tiles: `drape: { raster, faces, opacity }` in `addTiles3d` (or `setDrape`) lays a raster
  layer on the meshes' roofs, or all their faces, as Cesium's imagery on 3D Tiles (an ortho on the untextured
  buildings, a solar potential on the roofs); `ground: false` on a raster keeps it off the ground, its tiles loaded for
  the 3D layers it is draped on. The An ortho on the roofs example (TypeScript, React, Python, React Native).
- `antialias` (`GeoMapOptions`, default true): `false` draws the canvas without multisampling, as MapLibre does. On an
  integrated GPU, a network's wide halo over a region costs up to four times less.
- The benchmark's camera moves against MapLibre (`/bench/?scenario=moves`, `bun run perf moves`).

### Performance

- Camera moves over a large network (issue #138, geo-reach: the network of Île-de-France and its halo, an Intel UHD):
  from 21 fps (95th percentile 133 ms, frames up to 433 ms) to 56 – 57 fps (worst frame 50 ms) with `antialias: false`.
  A network's halo works out its values at its vertices, interpolated, rather than at each of its pixels (the lines
  keep theirs, where two fronts meet), and is drawn at half the resolution then laid over the frame (without relief
  nor swipe; its blur hides the coarser grid): a quarter of its pixels to blend.

## [1.15.0] - 2026-10-29

With `isard-react-native` 0.4.0 and `isard-map` 0.4.0 (Python).

### Added

- The Python reference (docs › Python › Reference), made from the package's docstrings and checked; how to read the
  TypeScript reference from Python; the layers' pages show their code in Python beside TypeScript.

### Changed

- The engine's `setVectorTile` and `setVectorTileMesh` take the features' sublayers (one each) in place of their count:
  the translucent lines and buildings of a vector tile are drawn so by sublayer.

### Performance

- A flow layer uploads the rows of its moving particles only (the whole table, up to 4 MB, each step before).
- The draped layers' tables are rebuilt only for relief arriving over them, written over in place (every elevation tile
  anywhere rebuilt every draped layer's table, frame after frame while the relief loaded).
- One translucent feature of a vector tile no longer sends every line sublayer to the stencil and every building
  sublayer to a depth prepass: by sublayer.
- One depth of the scene from the camera a frame, shared by the labels, the shadows, the panorama and the viewshed.
- The models' frames from their instances' sines and cosines (no trigonometry a vertex); glTF accessors read faster.

### Fixed

- Python: the keys of a ground's `textures` and of a TopoJSON's `objects` are no longer turned into camelCase.
- A raster stack draws its finest source's tiles: an ortho to z20 over a plan to z19 was drawn at z18, and a region's
  layer at the bottom of a stack hid the world's layers above it zoomed out.
- Ground layers draw with no raster layer nor relief under them (a heat map over vector tiles), and across the
  antimeridian (they vanished once the center crossed it).
- No more endless frames on a slope at a high pitch; the relief's skirts deep enough for steep slopes (cracks).
- Flow particles born across the antimeridian, never off screen; a flow stepped by a time that is not a number no longer
  freezes.
- Circles and model instances placed exact on layers as large as the world (some 0.6 m off before).
- A vector tile layer's circle program deleted with it (one leaked per style change).
- The decoders bounded by their data, a malformed file an error rather than gigabytes allocated: NetCDF's records (a
  streaming file read), GRIB2's packings (a constant field, the groups' lengths, the secondary missing values), 3D
  Tiles' property and batch tables, LAZ chunks, COPC pages. NetCDF longitudes going west no longer mirrored; glTF
  triangle strips and fans drawn (they were dropped).

## [1.14.0] - 2026-10-28

With `isard-react-native` 0.3.0 and `isard-map` 0.3.0 (Python: its `geoplateforme_wfs` asks page by page as isard
does, `srs_name`; isard 1.14.0 in its widget).

### Added

- The examples' versions kept in step: the visual tests draw each example's Python version (its script's state replayed
  by the notebook widget, its WFS answered from the recorded fixtures) and its React Native version (on React Native for
  Web) and compare them with the TypeScript version's picture; a version that drifts fails. Python's
  `geoplateforme_wfs` asks for its pages as isard does (`srs_name` too); a data layer's options take `{ $js }`.

- isard's whole API from React Native: the view's `api` (the map of the page) gives handles whose methods run in the
  page, typed by isard's method names; `make`, `module`, `valueOf`, `get`, `set`; `ref`, `js`, `prop`; the app's
  functions as callbacks, dates and bytes passed. Every example in React Native beside its TypeScript, React and
  Python (36, run on React Native for Web), and the documentation's page of the whole API.

### Fixed

- The travel times of the network example (TypeScript and React): the run kept its times in a `Float32Array` and turned
  away the nodes whose time rounded below the one pushed; 18 nodes of 1931 were reached. In double precision now, as
  the comparison of the example's versions showed.

## [1.13.0] - 2026-10-28

With `isard-react-native` 0.2.0 and `isard-map` 0.2.0 (Python).

### Added

- isard's whole API from Python: a method of the map in snake_case (`m.vector_tiles(…)`, `m.set_sun(…)`) runs in the
  page and answers a handle whose methods are called the same way; `m.new(class, …)`, `m.module(entry)`, `ref()` for
  isard's exports, `js()` for an expression run in the page, Python functions as callbacks, `then=` for an answer,
  dates and bytes passed. The Python of every example the widget can draw, beside its TypeScript and React; the
  documentation's Python introduction shows the basic example's map as its Python made it. In the page of
  `isard-react-native`, the `invoke` message the widget sends.
- isard in Jupyter: the Python package `isard-map` (`packages/python`, PyPI), a notebook widget (anywidget) running
  the page of `isard-react-native`; `Map(center, zoom, …)` with GeoMap's options, `add_circles`, `add_lines`,
  `add_fills`, `add_extrusions`, `add_tiles3d` or `add(type, data, …)`, GeoDataFrames as data (brought to WGS 84),
  `prop(name, default)` for an option read from the properties, a ramp's `values` from a column, `fly_to`, `ease_to`,
  `set_camera`, `m.camera`, `on_click`; `geoplateforme_wfs` for the Géoplateforme's WFS. The documentation's Python tab;
  the Python of six examples beside their TypeScript and React.
- `isard-react-native`: an option read from each feature's properties as plain data (`{ property, default }`), a
  ramp's `values` set in place as the data are; `start` takes a container and returns what destroys the map.
- The Space Shuttle Discovery example (TypeScript and React): the Smithsonian's scan (CC0, a Draco GLB of 150,000
  triangles, 2048 px textures, kept next to the page) at full size beside the Udvar-Hazy Center's hangar that keeps it,
  among OpenFreeMap's buildings as geometry, in the sun; also in the mobile app.
- The My location example (React Native, in the documentation's Mobile tab): the phone's position from `expo-location`,
  a dot within the circle of its accuracy, a button following it.

### Changed

- The documentation's home page: a wall of the examples' pictures, each opening its example, and the same map in
  TypeScript, React, Python, React Native and QGIS, a tab each.
- The licence's copyright: © 2026 Institut National de l'Information Géographique et Forestière, as the IGN's other
  repositories have it (the code stays MIT); the README lists the data files kept in the repository under their own
  licences (an OpenStreetMap extract, ODbL; a Smithsonian model, CC0).

## [1.12.1] - 2026-10-28

### Changed

- A lower quality also runs fewer workers, keeping fewer decoded tiles: `'medium'` two of them (32 tiles), `'low'` one
  (16), `'high'` up to four (96) as before. A phone's page grew with them as the map moved, each worker its own heap,
  its decoded tiles and its modules: Paris tilted on a phone, twelve moves, 640 MB instead of over a gigabyte.
- The examples' buildings without their glass windows by day (`facades` left off in the 3D vector map and Paris by
  night, whose lit windows stay); the option stays.

## [1.12.0] - 2026-10-28

### Added

- isard on a phone (`apps/mobile`): an Expo app of the examples, each one full screen and laid out for a phone, opened
  in Expo Go (the documentation's new Mobile tab: asking for access, the QR code; React Native moved there). Its pages
  make their maps at the medium quality unless an example says otherwise. `isard-react-native` exports `WORKER_SHIM`
  and `inScript`.

- Areas and heights in the Measure example (TypeScript and React): its points make a line (each segment's length in
  space and rise), a polygon (its area on the ground and in space, a sloping roof's own surface, its perimeter) or each
  one a height (its line down to the ground), drawn in space and labelled.

### Changed

- A lower quality also stops the vector tiles toward the horizon: `'medium'` and `'low'` hold them up to three times the
  screen center's distance. A tilted view of a city held its tiles out to the horizon, each one its whole detail over
  square kilometres and mostly above the screen's top edge: Paris tilted 65° on a phone takes a page of 720 MB instead of
  940, the view the same (iOS closes a page past about a gigabyte).

## [1.11.0] - 2026-10-27

### Added

- The map's quality, for weaker devices: `quality` (`GeoMapOptions`, `map.setQuality`, `<IsardMap quality>`) draws
  fewer pixels (`'medium'`: at most 1.5 a CSS pixel; `'low'`: one, and no sun's shadows) and coarser 3D Tiles far away;
  `'auto'` starts high and steps down while the frames of a move stay slow (the `'quality'` event, `getQuality`). The
  Bâtiments 3D example takes `'auto'`.

- The light way under 3D buildings on the relief, some three times as fast a frame: the ground as images
  (`tiles.raster`), the buildings and the streets alone as geometry (`isStreet`, now exported; `<Raster>` in React's
  `<VectorTiles>`). The Bâtiments 3D example takes it, its streets still glowing at night. `VectorRasterOptions` names
  `raster`'s options.

- 3D Tiles colored by their features' properties: `featureColor` (in `addTiles3d`, `setStyle`, and the React layer's
  props) gives each feature a CSS color from its properties (a thematic map of the buildings: their height, their use),
  or the layer's color. Each tile asks once when first drawn and again when it changes, its colors a table on the GPU
  read by the feature's number. The 3D Tiles features example colors its buildings by height.
- Lines in space: `addLines({ altitudeReference: 'ground' | 'sea' })` stands each point at its third coordinate,
  metres above the ground or the sea, the line drawn in the scene's depth (hidden by the buildings, 3D Tiles and hills
  in front of it); without it, the lines lie on the ground as before. The Measure example draws its line so.

### Fixed

- Hitches while the camera moves over the relief: `unproject` (and `metersPerPixel`, which the trees, the street
  lamps and the furniture ask as they follow the view) read the relief's altitude back from the GPU, a read that waits
  for the frame; it now reads the copy of the relief kept on the CPU, the GPU only where none is loaded. Over the
  Bâtiments 3D example, the longest frame of a turn from 51 ms to 10.

- A layer added while the WebGL context was lost but before the browser said so threw (an empty error from the
  engine, React's tree unmounted): it is kept and made with the others on the next engine.
- 3D Tiles whose upper tiles are empty groupings over tiles of the finest level only (the IGN's Bâtiments 3D) were
  drawn whole up to the horizon in a tilted view, their screen-space error never weighed: an empty grouping tile now
  keeps its own error (as in Cesium), only a grafted external tileset is always gone through. Bâtiments 3D at a pitch
  of 80°: a third less GPU time per frame, and the tiles drawn no longer pile up as the view moves around.

## [1.10.0] - 2026-10-27

### Added

- `isard-react-native` (packages/react-native): the map in a React Native app, `<IsardMapView>` holding isard's page
  in a WebView, driven by its props (the map's options, its layers as `map.add` takes them) and its ref (`flyTo`,
  `easeTo`, `getCamera`, `pickSurface`…), the taps and the camera's stops told back. On the web, the same view holds
  the page in an iframe with the same messages: the Places example runs on React Native for Web, its page in the
  documentation (React, React Native).
- 3D buildings in the vector map: `vectors({ buildings3d: batiments3d() })` draws a 3D Tiles tileset (the IGN's
  Bâtiments 3D) with the layer, in place of the style's raised buildings where the tileset covers, the style's kept
  elsewhere (a town it has none of yet, abroad). The coverage is read from the tileset's children (`tilesetCoverage`,
  a child tileset read when a tile meets it: Brussels out of the Nord's first box); `layer.buildings3d` for picking;
  `<Geometry buildings3d>` in React. The Bâtiments 3D example uses it.
- 3D Tiles' facades: `addTiles3d({ facades: true })` or `tiles3dLayer.setFacades(true)` gives the walls of the
  untextured meshes (the IGN's Bâtiments 3D) windows as the vector tiles' buildings have, glass by day and lit at night;
  their faces lit as those buildings' are (the walls by the side they face, the roofs by their slope).
- A drag that turns and tilts the map (right button, Ctrl or Shift) goes around what it grabbed, a roof or a mesh as
  the relief, which stays under the pointer (as in Google Earth), rather than around the street under the screen's
  center; `map.setRotateAroundPointer(false)` turns around the center again.
- The Measure example: lengths in space between points clicked on the roofs and the ground (`map.pickSurface`), each
  segment's rise, the line drawn over the map; an application's tool built on the map's API.
- Touch: two fingers side by side moving up or down together tilt the map (as MapLibre and Google Earth take them);
  any other move of two fingers is still a pinch (zoom, turn, pan). The examples on a phone: their panel along the
  bottom, scrolled within a part of the screen, folded by its title.

### Changed

- The Bâtiments 3D example: its buildings a neutral grey, without the windows of the facades, the camera tilting up to
  the horizon (`maxPitch: 85`).
- The documentation: the roadmap by priority (a table at its top, P1 to P4, and what's next on the home page), a
  React Native page, Layers in the API menu.

### Fixed

- Fills and extrusions: ring offsets running backwards no longer read the same points again and again. A ring starting
  before the end of its polygon's previous rings starts at that end, so a polygon never costs more than its points (the
  fuzzer's input piled one ring as 98 identical holes, earcut taking over 150 ms where it now takes under 1 ms).
- Tiles that never came on a still map:
  - a raster or relief tile that failed was asked again only at the next move: it now is once its cooldown is over;
  - a raster request that hangs (no answer, a proxy holding the connection) is given up after 30 s and counted a
    failure, where it held one of the requests allowed for good;
  - the vector tiles' requests in the basemap workers are given up after 30 s too;
  - a vector tile that failed (`vectors()`, extrusions, trees, lamps, furniture) is asked again after a pause (1 s,
    doubled up to 30 s), not only at the next move.
- A lost WebGL context: the map's engine is freed at once and its calls go to one that does nothing until the context
  is restored, the next engine taking the camera set meanwhile. A vector tile uploaded meanwhile threw "more than this
  GPU takes (0 at most)" (the limits of a lost context read 0), and freeing the old engine on the context restored
  raised a warning for each of its GPU objects (#87).

## [1.9.0] - 2026-10-26

### Changed

The API made one way of doing each thing (no aliases kept: each old call → its new one):

- `map.camera.get()`, `.set(c)`, `.easeTo(c, o)`, `.flyTo(c, o)`, `.bounds()`, `.firstPerson()`, `.setFirstPerson(v)`,
  `.project(p)`, `.unproject(p)` → `map.getCamera()`, `map.setCamera(c)`, `map.easeTo(c, o)`, `map.flyTo(c, o)`,
  `map.getBounds()`, `map.firstPerson`, `map.setFirstPerson(v)`, `map.project(p)`, `map.unproject(p)`.
- `map.query.feature(p, o)`, `.surface(p)`, `.surfaceAt(l)`, `.elevationAt(l)`, `.metersPerPixel(p)` →
  `map.pickFeature(p, o)`, `map.pickSurface(p)`, `map.surfaceAt(l)`, `map.elevationAt(l)`, `map.metersPerPixel(p)`.
- `map.effects.viewshed(o)`, `.sun(o)`, `.swipe(o)` → `map.setViewshed(o)`, `map.setSun(o)`, `map.setSwipe(o)`.
- `map.pick(point, radius, layers)` → `map.pick(point, { radius, layers })` (`PickOptions`, as `pickFeature` takes).
- `map.addPmtiles(url, options)` → `map.addPmtiles({ url, ...options })` (`url` in `PmtilesOptions`).
- `vectorTiles.destroy()` → `vectorTiles.remove()`.
- `before` on every `add…`: one `Placement` interface (`{ before?: Layer }`) that every `…Options` extends;
  `addNetwork` and `addTiles3d` take it too (they had none).
- `panoramas.remove()` (new): the walk ended, the panorama hidden, the set forgotten by the map (the map kept every set
  until `map.destroy()`).
- A request that fails says so as one: `isard: <url>: HTTP <status>` (six formats before), and every error and warning
  of the library begins with `isard:`.
- The rules of adding and removing (which `add…` returns a `Promise`, which a layer at once with its `ready`) in
  [Concepts](https://ideal-adventure-zqn6y6p.pages.github.io/guide/concepts#adding-and-removing).
- Inside, for readability: the basemap worker's messages in `workers/basemap/protocol.ts`, its jobs a table by work
  type; `layers/layers.ts` split into a file per layer; shared helpers (`RAD`, `metresAt`, `tileUrl`, `clamp`,
  `fetchOk`); the docs of the tree (`develop.md`, `architecture.md`) as it stands.
- The crates, for readability: the programs' uniforms by name, the tables uploaded by their texture and format, the
  3D Tiles and vector tiles layers split into files, their shaders built as the others are, one naming of drawing
  (`draw`, `prepare`, `draw_*`), the versions they share in `[workspace.dependencies]`, the rules in
  `crates/README.md`. The view's bounds stop at Web Mercator's 85.0511° (85.06° before).

### Fixed

- React: the layers of the components are drawn in their declared order even when one comes later than another: a
  `<Geometry>` waits for its tiles, so a `<Layer type="tiles3d">` declared after it came first and the ground of the
  geometry was drawn over the buildings. Each component takes its place when it first renders (`LayerOrder.rank`);
  the Bâtiments 3D example drops its `order={1}`.
- The Bâtiments 3D example stood its buildings some 40 metres over a flat map: their heights are altitudes, so the
  example now has the IGN relief under it (`terrain: { model: 'ign' }`), as `batiments3d()`'s doc now says.

## [1.8.0] - 2026-10-26

### Added

- `panoramaxSequence(sequence, { around, max, api })` reads a long sequence around a photo (the page holding it, then
  half before and half after): a survey car's day is thousands of photos, the 2000 first of them far from the one
  clicked. The Panoramax example walks a 360° photo's sequence from that photo.
- The Panoramax 360° example (TypeScript and React): a walk in a survey car's 360° photos along the Louvre, each
  projected onto the city around.
- The Bâtiments 3D example (TypeScript and React): the IGN's buildings of France in 3D (a beta, its server now
  answering isard's documentation) over the 3D vector map in place of its raised buildings, picked with their BD TOPO
  attributes, by day and by night.

## [1.7.0] - 2026-10-26

### Added

- 360° photos at street level: `addPanoramas({ photos })` takes equirectangular images (where each was taken, the way
  its middle faces), projected onto the scene around and walked along as a vehicle's panoramas are (the engine's
  panorama pass: a camera without focal read as equirectangular). `panoramaxSequence` reads a Panoramax sequence's
  photos in their order, `panoramaxPanoramas` gives its 360° ones; in the Panoramax example, From there on a 360° photo
  walks in its sequence (the wheel, Z and S).
- The BD TOPO's roofs at their height: `bdtopoRoofs()` raises a building to its ridge under a roof from its eaves to
  its ridge (`altitude_minimale_toit`, `altitude_maximale_toit`; flat under half a metre) where the BD TOPO gives them
  (most of the towns, not Paris yet), else to its `hauteur` (its eaves) under a roof generated within;
  `bdtopoBuildings` uses it, as the Buildings examples do (the React one now with roofs too).
- Street furniture: `tiles.furniture()` places, from OpenMapTiles' points of interest of the street, a bus shelter at
  each bus stop, waste baskets, post boxes, drinking fountains (Wallace's) and bicycle racks, each facing the nearest
  street, and benches along the pedestrian streets and the paths of the parks and gardens; made here as glTF models
  (no file to download), one instanced draw a kind, all of them near the camera and fewer away from it. The street lamps and the furniture share their placing
  (`placed`: the workers' things around the view); a model's translucent color is blended. The 3D vector examples show
  them. About 0.7 KB gzipped more for the basemap worker.

- React: `<VectorTiles>` holds the vector tiles of a style, its children drawing from them with one set of tiles and
  workers: `<Geometry>`, `<Trees>`, `<Lamps>`, `<Furniture>`, `<Extrusions>`, `<Labels>`, their options as props
  (compared by value: an object written inline keeps the layer); `useVectorTiles()` for a part of your own. The React
  examples drop their components of an effect and a second `vectorTiles()` of the same style (its tiles fetched and
  cut twice); `<VectorGeometry>` stays, a `<Geometry>` with tiles of its own.
- `Layer.removed`; a layer of a `VectorTiles` removed stops following the view (its tiles no longer asked for), the
  others going on.

### Fixed

- A map could be idle before its vector tiles were there: the engine knows only the tiles it holds, so once the
  engine with 3D Tiles came (a model, trees, street lamps added) and the tiles were cut again from the workers' cache
  (nothing on the network meanwhile), 'idle' came with no city drawn (`whenIdle`, the visual tests: Paris by night
  blank now and then on the CI). The map now waits on the work of its vector tiles (the workers' cuts, the uploads
  over frames).
- An IFC model's worker failing once the model is open rejects the answers awaited (a storey's meshes, an element's
  properties), which hung.
- A vector layer removed no longer uploads the tiles still waiting (it reached a freed engine after `map.destroy()`).
- The labels' workers read the buildings' heights only when the labels hide behind them (`occluded`).
- A `roof:shape` the engine does not know is generated with `roofs: 'generated'` on `extrusions()` too, as on
  `vectors()`; an explicitly flat roof no longer sends its building's whole outline.

### Changed

- The trees run on the street lamps' and furniture's placing (`placed`, the simplified trees far away an option of
  it); the code of the vector tiles' workers and of the engine tidied (helpers shared, the style's floats and the
  engine's texture units named). The engine and the basemap worker 0.1 KB gzipped more each.

## [1.6.0] - 2026-10-26

### Added

- IFC models, further: each storey meshed when asked (`storey.load()`, `storey.elements`): a large model's storeys
  one at a time, those in view only; `model.place`, where the model stands, from its `IfcMapConversion` in a projected
  CRS isard knows (the conversion's rotation and scale, the project's unit, the grid's convergence) or else its site's
  latitude and longitude turned by its true north; `ModelLayer.setHighlight(feature, color)` tints a feature (an IFC
  element picked). The IFC models example meshes its storeys one after the other, places FZK-Haus by its true north and
  highlights the element clicked; the georeferenced BIM scene example (TypeScript and React): buildingSMART's scene, one
  IFC file per discipline, each placed by its own map conversion, fitting together.
- IFC models (BIM): `loadIfc(url | bytes)` of `isard/formats` reads an IFC file with web-ifc (ThatOpen, MPL-2.0;
  fetched on first use from jsDelivr, or `webIfc`: a folder of yours) in a worker of its own: each storey a glTF binary
  for `addModels`, each element a feature of it (its IFC class, name, storey), its properties on demand
  (`model.properties(element)`: attributes, property and quantity sets), its site (`IfcSite`'s latitude and
  longitude). A model with features (`_BATCHID`, `EXT_mesh_features`) is picked by feature: the hit's `index` is the
  element under the point. The IFC models example (TypeScript and React): the KIT's FZK-Haus at its site in Karlsruhe
  and buildingSMART's Duplex, storey by storey, an element's properties on a click.
- COLLADA models (BIM and CAD exports): `loadCollada(url)` and `parseCollada(text, images)` of `isard/formats` read a
  `.dae` into a glTF binary for `addModels({ data })`: its meshes where its scene's nodes put them, in metres and turned
  from its up axis to glTF's, its materials' colors, transparencies and textures. The examples' new BIM section: A
  BIM building (iTowns' sample building on the IGN's orthophotos and relief, in TypeScript and React), and Inside a
  shopping mall moved there.
- Panoramax, the open street-level photos of the IGN and OpenStreetMap France: `panoramaxStyle()` gives its MapLibre
  style (its sequences and a dot at each photo, drawn as any style by `vectorTiles().vectors()`), `panoramaxPicture(id)`
  a photo's data from its STAC API (where and when, its heading, its field of view, its images, its producer and
  licence, the photos before and after it), `panoramaxPhoto` the photo for `addPhoto`. `map.addPhoto` stands any photo
  where it was taken, facing its way (a glTF of the photo made by the page: flat on a frame across its field of view, a
  360° one on a band round its camera, each pixel where the camera saw it); from its place (`setFirstPerson`) it lies
  over the buildings it shows. The Panoramax example (TypeScript and React): a dot clicked, its photo in 3D, the photos
  before and after it, the eye in its place with the photo left of a line dragged and the 3D map right of it.
- `labels({ occluded: true })`: the labels hidden by buildings another `vectorTiles()` raises (a `<VectorGeometry>` of
  the same style, as in the React examples).
- Street lamps: `tiles.lamps()` places them along the style's streets (30 m apart, every other one on the other side,
  as far from the middle as the street's class says), their heads lit at night; `ModelLayer.setGlow(from, color)`
  lights any model from a height up at night (an additive pass of the model layer). The 3D vector examples show them.
  About 0.3 KB gzipped more for the basemap worker.
- `<VectorGeometry roofs facades>` in React (the roofs make the layer anew, the facades do not); `{ type: 'trees' }`
  for `map.add` and `<Layer>` (`map.addTrees`, its handle a `ModelLayer`).
- Landmarks: in `vectors()`, a building holding a theatre, a museum, a place of worship, a castle, a monument, an
  attraction or a town hall (OpenMapTiles' points of interest in its tile) has no office windows, and is floodlit at
  night (a warm light from the foot of its walls fading up them, each face as lit as it faces the lights): the Opéra
  Garnier no longer reads as offices in Paris by night. About 0.1 KB gzipped more for the basemap worker.
- The trees simplified far away instead of thinned: `trees()` draws every tree in full near the camera and, farther,
  a simplified model (a few faces: some 30 triangles instead of 100), thinned four times more gently, up to three times
  as many as the full ones (`treeModel` and `coniferModel` take `far`); the forest stays dense to the horizon.
- The models' instances placed by the GPU: uploaded once (until they or the relief under them change), each put in its
  east-north-up frame by the vertex shader, instead of each one's matrix made on the main thread at every frame the
  view moved. The trees example: four times as many trees for 3.6 ms a frame (2.7 for a quarter of them before).
- Trees of two kinds: `trees()` grows conifers among the broadleaved trees by their wood's data (OpenStreetMap's
  `leaf_type`, PLAN IGN's `nature`; OpenMapTiles' forests a third conifers), drawn on a layer that goes with the one
  returned (`coniferModel`, `TreeColors.conifer`); `map.addTrees({ data })` stands trees at the points of a source that
  has them (a city's street trees), conifers by their leaf type or genus, scaled to their height.
- The buildings' facades: `vectors({ facades: true })`, `addExtrusions({ facades: true })` (`VectorLayer.setFacades`)
  draw the windows on the walls, a grid of bays and floors along each wall and up from its foot, glass by day (some
  panes lighter, some darker), the same windows lit at night; far away, the walls' even tone. The 3D vector examples
  show them. About 0.7 KB gzipped more for the engines, no frame cost measured.
- The labels hidden by the buildings, as Mapbox GL's Standard style hides them: `labels()` of a `vectorTiles()` that
  raises its buildings (`vectors()` with a `fill-extrusion` layer, or `extrusions()`) hides a label whole when a
  building, a tree or a model stands before its anchor, and lifts a label in a building onto its roof (its style's
  `fill-extrusion-height`). `addSymbols({ occluded: true })` for any symbol layer. The solid scene's depth is read at
  five pixels around each label's anchor (taken from the sun's shadows when they drew it, no cost, else drawn once a
  frame), the label hidden where three stand nearer than it by more than some metres: no wavering on a roof or
  between close walls. About 1.1 KB gzipped more for the engines, 0.5 KB for the basemap worker.
- `addExtrusions({ roof, roofHeight })`: the extrusion layers' roofs, as `vectors()` builds them: flat by default, one
  of OpenStreetMap's `roof:shape` per building (hipped, gabled, pyramidal, mansard; the others as the nearest of them),
  or `generated` from its outline; their height as their slopes make it unless given. Changing them with `setStyle`
  builds the blocks again. `VectorTiles.extrusions({ roofs })` makes them as `vectors()` does (`'data'`,
  `'generated'`, `'flat'` by default). The buildings example generates the BD TOPO's roofs.
- `vectors({ roofs })`: the buildings' roofs, flat by default; as their data says when the tiles have it (`roof:shape`:
  hipped, gabled, pyramidal, mansard; `roof:height`), or generated from their outline (`'generated'`: hipped or gabled
  under 450 m², a mansard under 3000 m², flat past that and for courtyards). A roof is the lower envelope of planes
  rising from its outline's edges, built over the whole building and cut to each tile (its ridges go on across the
  tiles), fitted into the building's height. A concave outline (an L, a T, an H) is cut into wings where a wall carried
  on from an inward corner meets it, each wing roofed and closed by a gable against the next, their eaves level (a
  narrower wing's ridge lower); past six wings, flat. The 3D vector examples use the generated roofs. About 8 KB gzipped more
  for the engines and the tessellation module.
- `vectors()`: the lines' and buildings' patterns (`line-pattern` as tall as the line, repeated along it;
  `fill-extrusion-pattern` on the roofs as the fills' and along the walls), and the fills' patterns over the relief
  (the ground under each pixel from its depth, drawn once a frame when a patterned layer needs it; on the globe, their
  average color still).
- `vectors()`: the lines' `line-blur` (each feature's, their edges fading over it) and the fills' and lines'
  translations (`fill-translate`, `line-translate`, turning with the map unless `*-translate-anchor` is `viewport`;
  the fills picked where they are drawn).
- `vectors()`: the style's circle layers, their points drawn as circles facing the screen (`circle-color`,
  `circle-radius`, `circle-stroke-width` and `circle-stroke-color` with their opacities; picked by feature), and the
  fills' patterns (`fill-pattern`, `background-pattern`) from the style's sprite, anchored to the world and fading from
  one zoom's to the next's as MapLibre's (over the relief, a pattern's average color). The sprite's images go to the
  workers only for the raster path.
- `vectors()`: the lines joined as their `line-join` says (`miter`, MapLibre's default, bevelled past
  `line-miter-limit`; `bevel`; `round`, the only join before) and offset by `line-offset` (each feature's own,
  following the zoom; the ends of the pieces moved along their miters, so that offset lines still meet). Each line
  piece carries the directions of the line around it, 8 bytes more; about 2 KB gzipped more for the engines, 0.6 KB
  for the tessellation module.

- Texts along lines follow their bends (`placement: 'line'`, a vector style's `symbol-placement: line`): each glyph
  placed along the line from the anchor and turned with it, read left to right, its own box in the collision grid; not
  shown round a bend sharper than 45° between two glyphs or off the line's ends; on one line of text. A vector
  basemap's texts along lines repeat every `symbol-spacing`. Labels fade in and out (300 ms), keeping their opacity
  as their tiles come again. About 4 KB gzipped more for the engines.
- The labels' collisions worked out again every 300 ms while the map moves (and at once when it stops), as MapLibre's:
  in between the labels shown follow the map, their boxes as they were. The collision grid in cells of 16 pixels,
  reaching past the screen. A vector basemap's main thread as before its texts along lines (1.7 ms a frame over the
  3D vector example's drag).
- GRIB2 packed with CCSDS (data template 5.42), as Météo-France's AROME and ECMWF's open data come: `map.readGrids`
  decodes it in the grid module (CCSDS 121.0-B, as libaec codes it; tested against ecCodes, fuzzed). About 2.4 KB
  gzipped more for the grid module. The example Wind over France (AROME every 2.5 km through the hours of a run), in
  TypeScript and React.

### Changed

- The examples regrouped by what they show: Getting started, Data layers, Basemaps and terrain, 3D city (the vector
  maps), 3D data (3D Tiles, point clouds, models, panels, three.js), Street level (panoramas, Panoramax), BIM and
  indoor (IFC, COLLADA, a shopping mall), Flows, Analysis and comparison.
- Zooming a pitched 3D city with Panoramax over it jerked: a far tile's buildings (10 MB and more) went to the GPU in
  one upload, tens of milliseconds, and Panoramax's sequences (a point every few metres, most segments under a pixel,
  each drawn as wide as the line) loaded the GPU until it stalled the page. A large tile's blocks now go a part at a
  time over several frames (2 MB a part, the tile drawn once they all are there, the one it replaces until then), and
  the lines are simplified in the workers to a quarter of a pixel at the tile's zoom (no change on screen). Zooming
  the Panoramax example: 4 frames over 25 ms a zoom instead of 12, the long tasks' time divided by 2.5; the other 3D
  vector maps as before (vector-3d: no frame over 25 ms). The Panoramax example's line between the photo and the 3D
  map is dragged (it followed the cursor).
- Lines and circles (of `vectors()`, `addLines`, `addCircles`) drawn after buildings, trees or models are hidden
  behind them on a flat map too, as Mapbox GL's buildings hide its lines and circles (in relief they already were by
  the hills); a second style over a 3D city (Panoramax's) no longer shows through its buildings.
- The sun's light takes the color of its altitude (nearly white high up, golden under 15°, orange at the horizon) and
  the shadows the sky's bluer light, as dark as their opacity; the shadows soften far from the camera (their samples
  spreading up to three times as wide).
- `vectors()`: a filter reading the zoom holds as MapLibre evaluates it, at the whole zoom under the camera's, not at
  the level of the tile drawn (drawn from half a level under it, a tile of level 15 showed `['>=', ['zoom'], 15]`
  from 14.5): each feature styled with the zooms its filter holds over, which the engine checks at the camera's zoom.
- At night, the ground is darker where the buildings around hide the sky: the streets and courtyards read under the
  roofs, which kept the same blue (the sun's map drawn from straight above, its heights giving each pixel's share of
  the sky within 25 metres). Two depth passes more a frame at night, as by day with shadows.

### Fixed

- The floodlit landmarks flickered at night as the view moved: the lights were drawn a hair nearer than the walls
  they light, so a wall just behind another (the parts of a monument inside one another) caught light in streaks that
  came and went. The blocks' lights are now drawn only on the surfaces drawn (`invariant gl_Position`, depth `EQUAL`):
  at the Opéra Garnier, a third of the pixels changing as the view moves by a quarter pixel.
- A paint property set as a `vectors()` style loads (`setPaintProperty` right after `vectors()`, or `paint` of a
  `<VectorGeometry>`) was lost: the tiles cut under the former style before it came were never restyled.
- Paris by night flickered as the view moved: the parts of a landmark's building (the Opéra Garnier's stage tower,
  the Louvre's wings) were not landmarks unless they held its point of interest, and their dark walls with lit windows
  fought the floodlit walls along them; a building inside a landmark's, or holding its middle, is now one too (a
  neighbour against its wall is not). The lit windows, bright points on dark walls, sparkled far away where they shrank
  to a pixel: they now fade from bays of 6 pixels to 2 (the glass by day as before), a faint even glow in their place.
- `map.rebuildLayer` (a `<Layer>` or a bound layer made anew) moves the new layer's companions with it (the
  conifers of `addTrees`), and no longer places it under the old one's companions, removed with it.
- Zooming in a 3D vector map jerked as tiles came in: their meshes were all uploaded as they arrived, several in one
  frame (copying their buffers to the GPU, tens of milliseconds each), and the frames after waited on the GPU.
  `vectors()` now uploads them over several frames, 4 ms a frame (a tile out of view still drawn until its
  replacements are uploaded): zooming in and out of the 3D vector examples, 0 to 3 frames over 25 ms instead of 5 to 27.
- `vectors()` over the relief with no raster layer under it (`basemap: 'none'`): its fills showed nowhere, the shadow
  volumes they are drawn with finding no ground in the depth buffer. The relief's ground is now drawn (its depth
  alone) when no raster layer draws it first, over the tiles a raster layer would draw (#42).
- Zooming jerked and tiles blinked out: `vectors()` dropped a tile out of view once the tiles its own update asked for
  were there, not those an earlier update was still waiting for, leaving a hole for a frame or more; the labels of new
  tiles (thousands of features past the source's deepest level, shaped again at each whole zoom) held the main thread
  up to 200 ms. A tile out of view now stays drawn until every tile of the view is there, and the labels are shaped a
  slice at a time, a frame let through every 6 ms: zooming in and out of the 3D vector example, no frame over 50 ms
  (217 before), two long tasks instead of thirteen.

## [1.5.0] - 2026-10-24

### Added

- Two examples of analysis, in TypeScript and React: Rising water (the Seine rising through Paris over the IGN's
  terrain model, read as a grid and drawn by a ground shader, the floods of 2016 and 1910, the area under water and the
  depth under the cursor) and Elevation profile (the relief along a line from Chamonix to the Aiguille du Midi, its
  ends dragged, its chart linked to the map).
- The option types of `VectorTiles`' layers exported (`VectorExtrusionOptions`, `StreetWindOptions`, `StreetWindLayer`,
  `TreesOptions`, `VectorsOptions`, `LabelsOptions`, `LoadedStyle`). The wind examples say what the particles show;
  the examples' pages of the documentation take the page's width.

### Changed

- Flows lighter: the map is drawn again only when the field carried particles (none in view: the map idles, where a
  playing layer kept it drawing every frame); only the trails of the particles that move are drawn (about 6,000 of
  the 16,384 on a laptop's screen, fewer on a phone); `setWind` of the streets' wind sends two numbers, the engine
  mixing the flows of an east and a north wind it holds (no field rebuilt and copied, 2 MB, at each call); a model's
  next hour, once reached, becomes the field on the engine, only the hour after it sent; the fields copied once into
  the engine, not three times. Below street level, the streets' wind has no particles.
- glTF models and trees: each instance's own matrix computed once for the instances, not at every frame; the matrices
  of a view kept for the next pass or frame of the same view (the camera's and the sun's: computed once a frame each
  rather than once a pass, and not at all while neither moves). The example Trees: 3.3 → 2.5 ms of main thread a
  frame.
- `bun run perf`: the streets' wind, the WebGL draw calls a frame, the main thread's time a frame, and the frames a map
  left alone draws.
- The code split by concern for its readers: the engine's `engine.rs` (its camera, settings and frame loop in
  `engine/`) and `render/gl.rs` (in `gl/`), the vector tiles' `vectortiles.ts` (a file per layer in `vectortiles/`,
  their tile requests in one class, `TileRequests`).

### Fixed

- Across the antimeridian (Fiji, Chukotka), `extrusions()`, `trees()` and `labels()` ask for the tiles of both sides
  (the window round the center going on round the world), and the streets' wind lays the buildings of the other side
  a turn away, rather than missing them or asking for a column outside the world.
- A COPC file behind a server that ignores range requests and tells no length is no longer read whole for each node:
  its body is read no further than the range asked for, and the error says the server ignores ranges.
- Panoramas: the images of a panorama left before they arrived are no longer downloaded and decoded; a step of the
  walk that fails (an image not found) is told in the console, no longer an unhandled rejection.
- The Draco decoder runs under a Content Security Policy without `'unsafe-eval'` (its script imported from a `blob:`
  URL; evaluated only where `blob:` is refused). The Basis transcoder (KTX2) still needs `'unsafe-eval'`, its own
  bindings building functions from strings.
- `lambert93Grid` exported by `isard` itself too, as the API reference says of the `isard/geoplateforme` helpers.
- A basemap worker that failed to load no longer leaves the requests sent to it hanging: its tiles go to the other
  workers, and with none left each request fails at once (the relief, the labels, `readGrids`, the streets' wind).
- A raster source of a style that fails for a moment (a 503 on the hillshade) fails its tile, asked for again, rather
  than leaving the tile drawn without it for good.
- A streets' wind square the view left is no longer solved in its worker.
- The style's sprites are asked for again when one failed, rather than the icons and patterns missing for good.
- `vectors()`: the tiles drawn out of view after a recut (`fill-outline-color`, `fill-antialias`) are dropped. A tile
  the engine refuses (`extrusions()`, `trees()`, `vectors()`) is reported and asked for again, no longer an unhandled
  rejection.
- `vectorTiles()` on a destroyed map throws, rather than starting workers nothing stops.

## [1.4.0] - 2026-10-24

### Added

- Flows: `map.addFlow({ field, colors, width, speed, density, particles, trail, playing })` (and `<Layer
type="flow">`), particles carried by a field of velocities (a wind, a current: its east and north components on a
  grid of longitudes and latitudes, m/s), their trails animated on the globe and the relief and colored by speed;
  born in the view and as dense on screen at any zoom, moved by the engine in steps of a 60th of a second, their last
  positions kept on the GPU and drawn in 3D; `play`, `pause`, `step`, `setField`; `flowFieldFromImage` reads a field
  from an image. The example Wind (NOAA's GFS over the world), in TypeScript and React. About 4.3 KB gzipped more for
  the engine.
- A model's hours in a flow layer: `fields` at their times and `setTime` (a field between two hours their linear mix,
  the particles going on), `flowFieldsFromImage` for the fields of one image; the example Wind through a day (GFS every
  3 hours) with a clock.
- A model's files read in the workers: `map.readGrids(url | bytes)` reads GRIB2 (regular latitude/longitude grids,
  packed simply, in groups or in groups of spatial differences, NOAA's GFS as it comes, with or without a bitmap) and
  classic NetCDF (the CF conventions: scale, offset, fill values, times "since" a date) into `Grid`s, by a module of its
  own (`isard_grid_bg.wasm`, the crate `isard-grid`, 66 KB gzipped, loaded with the first file; `gridWasmUrl`);
  `windFields` pairs their wind's components by time into a flow layer's `fields`. The example Wind reads the GFS's
  GRIB2 file.
- The wind through a city's streets: `vectorTiles().streetWind({ wind, size, cell, height })`, particles at street
  level round the style's buildings (hidden by those in front of them), the flow a potential flow round their
  footprints computed in a worker by the grid module, `setWind` turning it at once (the flows of an east and a north
  wind combined); `windAt(fields, time, lonLat)`, a model's wind at a place and time. The example Wind in the streets
  (the GFS's wind around the Louvre at the hour of a clock), in TypeScript and React. A flow layer's particles are
  born only where its field has a value.
- `'osm-dark'`, OpenFreeMap's Dark style, and its `dark` and `fiord` styles in `OPENFREEMAP_STYLES`.
- Labels over the ground: `addSymbols({ height })` (and `<Layer type="symbols" height>`), metres over the ground (the
  relief under them), on a building's floor or roof; placed and drawn there.

### Changed

- Inside a shopping mall: its five floors stacked as they stand rather than one at a time, each floor, the walls and the
  names hidden on demand; its escalators and stairs climbing between floors, its lifts, toilets, information desks and
  entrances from OpenStreetMap; the shops' names at their floor.

## [1.3.0] - 2026-10-23

### Added

- `vectorTiles().vectors()`: the fills and lines of a MapLibre style drawn as geometry on the globe and the relief,
  tile by tile (cut in the basemap workers, `vectors` job), rather than into raster images: sharp at any zoom and
  pitch, in the style's order with each layer's zoom range, dashes, widths following the zoom, restyled without
  cutting the tiles again (`setPaintProperty`, `setLayoutProperty`), picked by feature with its style layer
  (`VectorLayer`); `<VectorGeometry>` in React (`paint` by style layer or as a function of it, `visible`, `order`).
  The tiles are made ready for the GPU in the basemap workers (their fills triangulated, their lines cut) by the
  tessellation module, `isard_tess_bg.wasm` (37 KB gzipped, the engine's own code, loaded with the first tile; the
  main thread does it without), the main thread only uploading them: on a scripted flight over Paris with the whole
  Positron style, half the main thread's time of the engine doing it, about that of the raster path. They follow the
  camera while it moves. Their geometry is the engine's only (the layer keeps what picking needs): an engine made
  anew, after a context loss or with 3D Tiles, has them cut again by the workers, about 1 MB of JavaScript heap less per
  tile of the whole Positron style. The example Vector basemaps draws the water so, in TypeScript and React. About 12 KB
  gzipped more for the engine.
- The swipe's `other` layers, shown on the other side of the line only (`setSwipe({ layers, other })`, `<SwipeOther>`
  in React): two meshes of the same place, each on its side, never drawn over each other. The example Swipe on a mesh
  (Strasbourg's photomeshes of 2018 and 2022), in TypeScript and React.
- Controls: `ScaleControl`, `SearchControl` (the Géoplateforme's geocoding by default, `geoplateformeGeocode`) and
  `MinimapControl`; the example Globe IGN (orthophotos, relief, PLAN IGN's vector tiles and labels over them, its buildings,
  the four controls), in TypeScript and React.
- `vectorTiles().extrusions()`: the buildings of vector tiles (PLAN IGN's `bati_surf`, OpenMapTiles' `building`)
  raised by the style given, their tiles following the view (decoded in the basemap workers, handed over as typed
  arrays); the Globe IGN example's buildings everywhere the map goes.
- Without relief, the camera settles on the 3D Tiles mesh under its center rather than at sea level, on its lowest
  surface around the center (the street, not a roof or a spire, nothing jumping as the map zooms): a mesh shown alone
  (`basemap: 'none'`), as in the example Swipe on a mesh, which no longer loads relief nor imagery under its meshes.
  The layers standing on the map's ground (blocks, models) leave the camera at sea level.
- 3D Tiles in the legacy `CESIUM_RTC` glTF extension (ContextCapture's exports), its center applied as `RTC_CENTER`.

- 3D trees: `vectorTiles().trees()` grows trees on the woods and grass of the vector tiles. The basemap workers
  scatter them on a jittered grid, the same ones each time a tile is cut. They are one instanced draw, dense near the
  view's center and thinned far away (`maxInstances`), with their colors as given (`TreeColors`, `treeModel`). Example:
  Trees (the forest of Fontainebleau over the relief).
- Buildings in `vectors()`: the style's `fill-extrusion` layers are raised to their height and base height in the same
  tiles, lit by the side they face.
- The sun's shadows: `map.setSun({ date } | { azimuth, altitude }, opacity, night)`, the `sun` option or
  `<IsardMap sun>`, with `sunPosition(date, lonLat)`. The solid scene (buildings, trees, models, 3D Tiles, the relief) is
  drawn from the sun into a 2048² depth map around the view, then a pass darkens what the sun does not reach, before
  the labels.
- The night: as the sun sets (from 6° above the horizon to 6° under it, or `night` set by hand), the frame is tinted
  in the blue of the night and the shadows fade. The windows of the buildings of `vectors()` and `extrusions()` light
  up, floor by floor and bay by bay, the same ones from frame to frame and wherever the view or the tile is. The
  streets glow, with `vectors({ streets })` or `<VectorGeometry streets>` choosing which ones. The labels turn light on
  dark.
- `vectors()` drawn closer to MapLibre: the lines' ends as their `line-cap` says, the fills' outlines
  (`fill-outline-color`) one pixel wide, and the colors following the camera's zoom across tiles of every level.
- Overzoom in `vectors()`: past the source's deepest level, its tiles are cut again into deeper ones down to level 18,
  with the filters and styles of their level. A building cut at a tile's edge rises no wall there.
- Examples: A 3D vector map (Paris from OpenFreeMap's Liberty style, all of it as geometry, a summer evening), Paris
  by night (a clock through the day), Inside a shopping mall (Westfield Les 4 Temps at La Défense floor by floor, from
  OpenStreetMap's indoor data), in TypeScript and React; the examples grouped by subject, each on one page with its
  TypeScript and React sources in tabs.
- `bun run perf`: the frames, long tasks and heap of the 3D vector examples while dragged, to run before and after a
  change of the drawing.

### Fixed

- With a sun, the labels are drawn after the shadows and the night: a layer stacked over a label layer is shaded and
  lit too. The lights are drawn on both faces of the walls (whichever way their rings wind) and in their columns of
  the swipe.
- `vectors()`: a tile's colors are judged translucent by their last zoom too. A tile stretched far past its level
  mixes its colors over its first zooms. An outline added or taken away (`fill-outline-color`, `fill-antialias`) cuts
  the tiles again instead of dropping their restyles.
- `trees()`: the cells are bounded per tile, so a small `spacing` no longer freezes a worker, and a ring of many
  points no longer overflows the call stack.
- At night, no glare toward the horizon: the windows fade out under two pixels a bay, and the streets' glow narrows
  and fades far away.
- `map.whenIdle()` on a map already idle, and the `ready` of a layer added to it that loads nothing (lines from
  data, the geometry of vector tiles), resolved by the next frame: they waited for an 'idle' that no frame sent.
- The examples' indexes of the docs: one row per example, the React ones listed again.

### Changed

- The large files are split by what they do: the basemap worker's jobs in `src/workers/basemap/`, the worker pool
  and the PMTiles layers out of `vectortiles.ts`, a vector layer's tile and its JavaScript API out of `render/vectors.rs`.
  `geo`'s modules are grouped (`view/`, `body/`, `mesh/`), the RAF20 geoid grid moved to `crates/geo/data/`, and each
  crate has a README.
- The models' relief altitudes are kept by position across instance sets. The tessellation's arrays are copied once.
  `extrusions()` follows the view while it moves.
- The docs: the React section written as a library's (installation, quick start, guide), the home page's features,
  the roadmap and the architecture (an interactive diagram) brought up to date.
- The repository that publishes and builds the docs chosen by its variables (`RELEASE`, `DOCS_BASE`); a contributing
  guide, a security policy, a code of conduct and the templates of issues and pull requests; the PLAN IGN tiles of
  two visual tests recorded, which no longer reach the network.

## [1.2.0] - 2026-10-22

### Added

- `isard/react`: `<Layer>` typed by the properties of its features and its handle by its `type`, a `values` prop
  (`setValues`) and its `filter` sent by `setFilter`; `<IsardMap hoverPicking>`; `<Control>` and `<CustomLayer>`. Each
  component in its own file. The `HoverPicking` type exported.
- Every example also in React (`examples/react/`), side by side in the docs (TypeScript and React groups); the live
  example above the code in the React pages; the install commands for npm, bun, yarn and pnpm.

### Changed

- Arrow functions, array methods and `const` across the TypeScript sources (loops kept where they are hot); blank
  lines around declarations and before returns, in TypeScript and Rust.
- Type guards in place of type assertions: the data read from outside (MapLibre styles, TileJSON, sprite indexes,
  panoramas' orientations and calibrations, WFS pages, TopoJSON, the viewer's messages) checked at run time, a clear
  error when it is not what it should be; `GeoMap`'s internals in `src/map/`.
- The Rust crates read by a newcomer: every public item documented (`missing_docs`), every `unsafe` justified
  (`undocumented_unsafe_blocks`), the failures of the functions returning a `Result` (`# Errors`), the long functions
  of a frame, a tile's arrival or a request split into named steps, the lint exceptions as `#[expect(…, reason)]`, one
  module layout (no `mod.rs`), the crates' shared fields in `[workspace.package]`; an Architecture page in the guide
  (the engines, the SDK, the workers, a frame, a tile).
- The Rust files grouped and split by subject: `render/features/` (lines, circles, fills), `render/backdrop/` (globe,
  sky), the camera, the shapes, the labels and the COPC point clouds in submodules, meshopt under `decode/`; the few
  duplicated blocks as shared helpers (0.41 % of the lines duplicated to 0.03 %).
- The crates' dependencies vetted by the checks (`cargo-deny`: known vulnerabilities, licences, sources); the
  Architecture page of its own, its diagram played step by step (a frame, a raster tile, a vector basemap tile, 3D
  Tiles), each part's role and files on click.

### Fixed

- A marker's popup opened before the marker is added to the map stays open (`Marker.addTo`).

## [1.1.0] - 2026-10-21

### Added

- `isard/react`: the map and what it shows as components, for React 18 and 19 (optional peer dependencies).
  `<IsardMap>` creates the map when it mounts and destroys it when it unmounts (StrictMode and the asynchronous
  creation handled), its options as props (the basemap, the relief, the zoom range… taken again when they change; a
  camera followed with `camera`), its events as `onClick`, `onMoveEnd`…; `<Layer type … />` takes the options of
  `map.add`, a change of its data or style sent by `setData` / `setStyle`, the layer made anew in its place when what
  changed is set at creation, the layers in their mounting order or by `order`; `<Marker>`, `<Popup>` and `<Panel>`
  of JSX content (portals); `<Viewshed>` (several drawn together) and `<Swipe>` (the layers in it); `useMap()` and
  `useMapEvent()`. A React section in the docs, and its example.

### Changed

- The package's sources in folders by theme (`engine/`, `layers/`, `basemap/`, `data/`, `ui/`, `util/`, `workers/`),
  their tests in the same folders; the entry points and their public API unchanged.

## [1.0.0] - 2026-10-21

The first stable version: its API is kept until 2.0 (additions only in between).

### Removed

The forms deprecated since 0.4 to 0.6, for an API to keep from 1.0 on:

- The former names of the Géoplateforme basemaps (`'plan'`, `'plan-grey'`, `'plan-vector'`, `'plan-grey-vector'`,
  `'ortho'`, and the `LegacyBasemap` type): an error names the new one (`'ign-plan'`…).
- The positional `RasterLayer.setStyle(opacity, saturation)`: `setStyle({ opacity, saturation })`.
- `DEFAULT_ATTRIBUTION`: `IGN_ATTRIBUTION`.

### Added

- `isard/vite`, a Vite plugin: nothing else to configure for a Vite application (the package kept out of the
  dependency pre-bundling and allowed to the development server; in a build, the engines and workers copied to
  `dist/isard/` and the maps of the page told where they are, the engines not copied twice).
- `assetsUrl`: the one folder isard's five files are served from, instead of five URLs.
- IGN presets: `preset: 'ign' | 'ign-3d' | 'ign-ortho-3d'` (`IGN_PRESETS`), the other options over them;
  `bdtopoBuildings(box)` (the BD TOPO buildings of a box, raised to their height) and `batiments3d()` (the IGN's
  Bâtiments 3D, `geoid` set, colored), the options of their layers in a call.
- `map.add({ type, ...options })`: a layer from a configuration (`LayerSpec`: `lines`, `circles`, `fills`, `symbols`,
  `extrusions`, `raster`, `ground`, `network`, `tiles3d`, `pointcloud`, `models`); `layer.ready`, resolved once the
  map has drawn the layer.
- The map's methods grouped by theme, the same as its own: `map.camera` (`get`, `set`, `easeTo`, `flyTo`, `bounds`,
  `firstPerson`, `setFirstPerson`, `project`, `unproject`), `map.query` (`feature`, `surface`, `surfaceAt`,
  `elevationAt`, `metersPerPixel`), `map.effects` (`viewshed`, `swipe`).

## [0.8.0] - 2026-10-21

### Added

- `setRequestHeaders(prefix, headers)`: headers added to every request isard makes to the URLs starting with a prefix
  (an access token for a private Géoplateforme stream, a server behind single sign-on), from the page, its workers
  (vector tiles, 3D Tiles, point clouds) and its engine (raster tiles, tilesets): for the whole page, again with a
  new token when it is renewed, without headers to stop.
- A color for 3D Tiles (`color` in `addTiles3d` and `setStyle`): it tints the textures of the meshes and colors the
  untextured ones (light grey without it).
- 3D Tiles features picked (`pickFeature`, 'hoverfeature'): a building of a 3D Tiles layer comes with its
  properties, from the tile's `EXT_mesh_features` feature IDs and `EXT_structural_metadata` property table (3D Tiles
  1.1: scalars, booleans, strings, enums) or a b3dm's `_BATCHID` and batch table (1.0, its JSON arrays); the
  Bâtiments 3D of the IGN give their BD TOPO attributes (cleabs, hauteur, nature, usage…).
- `geoid` for 3D Tiles whose heights are altitudes (NGF-IGN69) rather than heights above the ellipsoid, as the IGN's
  Bâtiments 3D: each tile raised by the RAF20 geoid, onto the IGN relief (44 m under it in Paris without).
- Untextured 3D Tiles meshes shaded: each face by its slope to a light from the north-west and above, as maps shade
  (the Bâtiments 3D were drawn flat); textured meshes keep the light of their photos.
- `map.elevationAt(lonLat)`: the altitude of the relief at a position, from the tiles the map keeps;
  `map.metersPerPixel(point?)`: metres on the ground per CSS pixel at a screen point, for a scale bar;
  `map.setDoubleClickZoom(enabled)`: a double click zooms or not (off while a drawing takes double clicks).
- `map.setSwipe({ position, layers, side })`: layers shown on one side of a vertical line only, the layers beneath
  them on the other (comparing two states of a place, two basemaps): rasters cut in the ground's pass, the other
  layers by a scissor; set again as the line moves.
- `Panel`: an element standing in 3D at a position (a video, a web page, a sign), `width` metres wide, facing
  `heading`, leant back by `pitch`, `height` above the ground: placed after each frame by a CSS 3D transform from
  the camera (`engine.localMatrix`), as the CSS3D objects of three.js.
- Panoramas (`map.addPanoramas`): the oriented images of a vehicle's cameras (Stereopolis, the iTowns immersive
  format: positions and attitudes in GeoJSON, Lambert-93 by default, the cameras' calibration with MicMac's radial
  distortion) projected onto the scene around the panorama shown, a backdrop sphere for the sky; `enter` walks from
  panorama to panorama at street level (the drag turning the eye, a click going to the nearest panorama, Z and S to
  the next and previous ones, the wheel to the nearest one ahead or behind), `exit` gives the camera back. Drawn by
  the engine with 3D Tiles (`addPanoramas` loads it). Seen from above, a panorama colors the street around it only (40 m),
  its backdrop shown at street level.
- A street-level camera (`map.setFirstPerson`): an eye above the ground looking any way, straight up included, its
  own field of view; the drag turns it, the wheel narrows its view.
- Examples: panoramas, swipe (the orthophotos of 1950-1965 against today's), 3D Tiles features (picked, tinted), 3D
  panels; the guide's page on panoramas and the street-level view, private sources, surfaces.

## [0.7.0] - 2026-10-20

### Added

- A height above the ground for markers and popups (`height` option, `setHeight(height, base)`) and for
  `map.project`: a raised marker has a stem down to what it stands on (`base` metres: a roof, a mesh; the ground by
  default), its popup raised with it. The viewshed example: each pin at
  its observer's eye, the cone's tilt and vertical field of view in its popup (120° by default, as an eye rather
  than a camera: the ground in front of a raised observer is in view).
- `map.pickSurface(point)`: what is drawn under a screen point, on the relief or standing on it (a roof, a wall, a
  mesh), its position and height above the relief; `map.surfaceAt(lonLat)`: the height of the top of what stands at
  a position, the scene drawn from above into one pixel (no jump across the edges of roofs, as the camera's ray
  would give).
- The viewshed's cone in 3D (`coneColor`): its fan through the axis, at the eye's height and tilted with it, from
  the eye to the range, solid where nothing hides it and faint behind the scene. The viewshed examples no longer
  draw the cone's edges on the ground (hidden under a mesh, wrong for a raised or tilted cone), and have an opacity
  slider. Their observers stand 1 m above what they stand on by default (0.1 m steps), the stem of the pin
  down to that surface; a dragged pin follows the pointer at once, what it stands on and the viewshed a few times a
  second and at the release.
- The viewshed on a mesh example: the textured mesh of Strasbourg (Eurométropole, 2022, 3D Tiles) around the
  cathedral, its walls and roofs hiding and tinted, an observer clicked or dragged onto the mesh standing on it; the
  observers of both viewshed examples in one shared module.

### Changed

- The viewshed's colors are multiplied into the scene instead of laid over it: textures and shading stay under the
  green and the red (a mesh no longer looks veiled). `opacity` sets how strongly they tint, 0.7 by default.

### Fixed

- Finer relief arriving under the center during a frame is followed by one more frame: the camera follows the relief
  before the frame's uploads, and a frame drawn from the former altitude could stay (the pitched Mars view of the
  visual tests drawn either way).
- The camera settling onto finer relief after a move ends where the relief puts it whatever order its tiles arrived
  in (each settle from the camera the move left, not from the last settle): the same view for the same relief, the
  pitched scenes of the visual tests stable.
- A map rebuilding its engine (the engine with 3D Tiles loaded, a context restored) keeps its viewshed, its
  panoramas shown and its street-level eye.
- 3D Tiles past their GPU memory budget no longer load without end: the tiles of the view that were not drawn yet
  (loaded, waiting for their siblings, or parents of drawn tiles) were unloaded first, then asked again, and so on
  (about 400 requests and 180 frames every 10 s over the Strasbourg mesh at zoom 18, pitch 70). The tiles of the view
  are now kept, and nothing more is asked past the budget: the view settles (in 20 s there), parents standing in.
- The viewshed over 3D Tiles still loading: its depth passes drew the finest tiles only, not the coarser ones standing
  in for those missing, and saw the relief under the mesh there (a tint floating beside the mesh). Its depth targets
  now have a stencil, and the meshes are drawn into them as the frame draws them.
- A view tilted to the horizon over 512 px tiles (the vector basemaps) no longer flickers without end: it wanted
  more tiles than the pool holds (105 at 63°, 193 at 70°, for 96 slots), each upload evicting a tile still drawn
  (the coarsest first, the far ones and their stand-ins), asked again, and so on: blank rectangles, tiles of the
  wrong level, a map never idle. The tiles a frame draws and their stand-ins are now held before its uploads, and
  only as many tiles are asked for as there is room left (the farthest wait, drawn with their stand-ins).
- Fewer tiles toward the horizon of a tilted view: past the screen center's distance, a tile may stay larger on
  screen the farther it is (up to 4 times), seen at a grazing angle and in the fog: about half as many tiles at
  70° (106 for the vector basemap over Montmartre, 193 before), 13 of them drawn with stand-ins instead of about 100. The views from above do not change.
- The labels of a tilted vector basemap follow the levels of its ground tiles: far away, those of lower zooms
  (fewer, bigger names) instead of the near ones piled up at the horizon; label tiles that failed are asked again
  after 3 s.
- `geoplateformeWfs` past 5000 features: the WFS returns 5000 per request, the rest of the box was missing (holes
  among the buildings of the viewshed example, 7015 of them). The pages are asked together after the first, which
  tells how many there are; `count` (default 50 000) caps the whole.

## [0.6.1] - 2026-10-20

### Added

- `GeoMap.setViewshed` takes several observers (16 at most): what any of them sees is seen, what is hidden from all
  those that reach it is hidden. The viewshed example: a click on the map adds an observer, a click on its pin opens
  its settings in a popup (one open at a time), a button removes it or all of them; on a building, the observer
  stands on its roof.

## [0.6.0] - 2026-10-19

### Added

- `GeoMap.setViewshed` (a prototype): what can be seen from a point within a range, tinted over the map, and what is
  hidden. The relief, extrusions, 3D Tiles and models are drawn from the observer into a depth cube, as for the
  shadows of a point light, and each pixel on screen compares its distance to the observer with it. All around, or
  one way only as a camera: a cone given by a direction, a tilt and angles of view. Only what the map loaded for its
  view hides anything. The viewshed example: from the Sacré-Cœur over Montmartre's buildings.
- The QGIS plugin "isard 3D view" (`integrations/qgis`, QGIS 3.28 to 4, `bun run qgis:package` → an archive for
  "Install from ZIP"): the viewer in a panel (Qt WebEngine) or the browser, served by a local server; the camera
  following the map canvas (and the other way round), vector layers sent as styled GeoJSON (extruded by a field),
  XYZ, WMS, WMTS, MBTiles, vector tiles and COPC point clouds, clicks selecting the features in QGIS.
- PMTiles (v3) archives read by range requests, without a tile server: `map.addPmtiles(url)` (a raster layer, or
  vector tiles drawn with a style, by default `basicStyle` of the archive's layers), `addRaster({ url: 'pmtiles://…' })`,
  and `pmtiles://` sources in a style (as MapLibre's protocol names them), their tiles read in the basemap workers.
  Directories cached per archive, gzip through `DecompressionStream`, `blob:` URLs; the reader exported (`PMTiles`,
  `zxyToTileId`, `tileIdToZxy`).
- The viewer (`apps/viewer`, built into `apps/viewer/dist`, not in the package): a full-window map for local files
  dropped or opened (GeoJSON, KML, GPX, TopoJSON, COPC, PMTiles, glTF), a list of layers, and a bridge other
  applications drive with JSON messages (Server-Sent Events and POST, `postMessage`, `window.isardViewer`): camera,
  basemap, relief, layers, selection to the viewer; ready, moves, clicks with the feature picked, errors back. Its
  local server, `bun scripts/viewer.ts [files…] [--port] [--open]` (`bun run viewer`): the viewer, the bridge with
  its state replayed, the files given with HTTP ranges, MBTiles as XYZ tiles (bun:sqlite), the files added as layers
  on startup; 127.0.0.1 only, other hosts and origins refused. The guide's page "The viewer" describes the protocol.

### Changed

- The package's modules grow by about 5.5 KB gzipped (comments included; in a bundle only when used) and the basemap
  worker by 1.6 KB, to 12.9 KB: the PMTiles reader.

## [0.5.1] - 2026-10-19

### Fixed

- A tilted globe stays a sphere longer: the blend into the Mercator plane is put off by how much farther than its
  center the camera sees, up to three levels (zoom 10 for a view along the horizon). Pitched views at zooms 5 to 7
  showed a flat ground up to a straight horizon, where the Mercator plane stretched the far ground towards the poles
  (Mars's northern ice cap behind Olympus Mons).
- A globe seen from close and pitched no longer shows only its base: the tiles of its first two levels are always
  split instead of being culled by their samples (a quarter of the world apart, they could all lie out of the
  frustum or of the cap the camera sees), and a tile's point nearest to the one under the camera is tested too.
- Finer relief arriving under a tilted globe no longer shakes the view (zooms 8 to 10, pitched): the eye stays still
  as on the plane, where it was only kept off the globe.
- While the globe blends into the plane, the ground under the cursor is the one drawn there (clicks, `ground`,
  dragging and zooming around the cursor): it was taken on the sphere or on the plane, whichever was nearer, tens of
  pixels off towards the edges of a pitched view.
- Under relief, a canyon or a basin at the horizon of the globe shows the halo beyond instead of the globe's base
  colour (Valles Marineris seen along its length): the base and the sky's sphere lie as deep as the body's lowest
  ground.
- The stars behind the globe no longer twinkle as it turns: a star is drawn at least a pixel wide, its light spread
  over it (narrower, it lit only the pixels whose centre it crossed), and a layer of stars too fine for the screen
  fades out.

### Added

- The globe example goes to the Moon and Mars with its arrows (a new map for each body).

## [0.5.0] - 2026-10-19

### Added

- Entry points by theme: `isard/formats` (KML, GPX, TopoJSON), `isard/projections` (CRSs, reprojection, WMTS grids)
  and `isard/geoplateforme` (the IGN's WMTS, WMS, WFS, the Lambert-93 grid); `isard` still exports all of them.
- Point clouds, `map.addPointCloud({ url })` → `PointCloudLayer` (`setStyle`, `stats`, `info`, `remove`): COPC files
  (LAZ 1.4 point formats 6 to 8 with their octree, read by HTTP range requests: the IGN's LiDAR HD), and 3D Tiles
  point clouds (`format: '3dtiles'`, the default for a `.json` URL). The octree traversed by screen-space error within
  a point budget (`pointBudget`, 3 million), the nearest, coarsest and most central nodes first, their downloads
  aborted once out of the selection, a GPU memory budget; colored by RGB, class (the ASPRS and LiDAR HD palette,
  `classifications` to recolor or hide classes), altitude (a ramp) or intensity; points of a fixed size or sized by
  the spacing of their level, round or square; Eye-Dome Lighting (`edl`); depth shared with the relief, the buildings
  and the 3D Tiles; `pickFeature` gives a point with its class, intensity, altitude, returns and color, read back from
  the GPU.
- COPC positions reprojected as they are decoded, in the workers: the CRS from the file's WKT (built-in CRSs, or
  `registerCrs`) or `crs` (any proj4 CRS), computed exactly on a grid of each node and interpolated within a
  millimetre; NGF-IGN69 altitudes (Lambert-93, the CC zones; `geoid`) raised by the RAF20 geoid height onto the
  ellipsoid of the relief; `verticalScale` (the WKT's vertical unit by default).
- The point cloud module, `isard_points_bg.wasm` (43 KB gzipped, the LAZ decoder of the `laz` crate): loaded by the
  decoding workers with the first COPC chunk, the engines do not hold it (`pointsWasmUrl` when a bundler moves it).
- Requests held to a rate (`requestsPerSecond`, 8 a second for the Géoplateforme), answers `429` asked again after a
  pause.
- 3D Tiles: `.pnts` tiles (positions plain or quantized, RGB, RGBA, RGB565, constant colors, normals plain or
  oct-encoded, `3DTILES_draco_point_compression`) and glTF points (mode 0, meshopt, quantization, Draco), lit by their
  normals; `pointSize` in the style of a 3D Tiles layer.
- The point clouds example: Notre-Dame de Paris in the IGN's LiDAR HD; the Géoplateforme guide on LiDAR HD.

### Changed

- The engine with 3D Tiles is 385 KB gzipped (was 345 KB): the point clouds (their program, the COPC layer, the pnts
  and glTF points); the engine without 3D Tiles does not change.

## [0.4.0] - 2026-10-18

### Added

- Icons in the symbol layers: a vector basemap's icons from the `sprite` of its style (one sprite or several with
  their ids, `@2x` on high-density screens), points of interest, road shields with their numbers centred, one-way
  arrows every `symbol-spacing` along the roads; `icon-image` (tokens and expressions), `icon-size`, `icon-anchor`,
  `icon-offset`, `icon-rotate`, `icon-rotation-alignment`, `icon-allow-overlap`, `icon-ignore-placement`,
  `icon-optional`, `text-optional`, `text-ignore-placement`, `icon-text-fit` with its padding (an image's `stretchX`,
  `stretchY` and `content` kept), `icon-color` of signed distance field images, `icon-opacity`. The text and the icon
  of a label have their own boxes in the collision grid. The images used are packed into one RGBA atlas.
- `map.addImage(name, image, { pixelRatio, sdf, stretchX, stretchY, content })`, `hasImage`, `removeImage`, and the
  symbol layers' `icon`, `iconSize`, `iconAnchor`, `iconOffset`, `iconRotate`, `iconRotationAlignment`, `iconOverlap`,
  `iconOptional`, `iconTextFit`, `iconTextFitPadding`, `iconColor`, `iconOpacity` and `textOptional`; `overlap` also
  takes `'allow'` and `'ignore'`; `placement` may be a function of the feature.
- Custom layers: `map.addCustomLayer({ renderingMode, onAdd, render, onRemove })`, the page's own WebGL drawing (raw,
  or a three.js scene) called at its place among the layers in every frame, as MapLibre's; `frame.matrixAt(lonLat,
altitude)` gives the model-view-projection of a local east-north-up frame in metres there, made in f64 relative to
  the camera (exact at any zoom, on the plane and the globe); `'3d'` shares the depth buffer of the relief, the
  buildings and the 3D Tiles; the WebGL state the page changes is set back after it; `onAdd` again after a context
  loss. The `threejs` example.
- glTF models: `map.addModels({ url | data, instances: [{ lonLat, altitude, heading, pitch, roll, scale }],
altitudeReference })`, a glTF binary drawn at positions in one instanced draw per primitive, decoded as 3D Tiles
  content is (meshopt, quantization, Draco and KTX2 in the workers), standing on the relief by default, with depth;
  `setInstances`; `pickFeature` gives the instance's index. Textured surfaces unlit as the 3D Tiles, the others in
  their material's base color, lit from above. The first model loads the engine with 3D Tiles, as a 3D Tiles layer
  does. The `models` example.

### Changed

- A vector basemap's text written over its icon (a road shield's number) is drawn with it, no longer left out;
  `text-rotation-alignment: viewport` keeps a text along a line horizontal; `symbol-placement` may be an expression;
  past the source's deepest level, the labels take the style's layers of the view's zoom (points of interest at 17).
- The decoder keeps the base color factor of a glTF material (`color` of the decoded primitives, when not white).

## [0.3.0] - 2026-10-18

### Changed

- Fill layers share their vertices (the caps index the points of the rings, the walls stand on them) and build the
  prism of the relief only on their first frame in relief: 100,000 pentagons upload 17 MB flat and 49 MB in relief,
  instead of 123 MB either way, and are triangulated in 37 ms instead of 59.
- Extrusion layers draw only the blocks in view: a batch is sorted by square of a grid over its blocks, as the
  lines and fills are (one batch for a whole city drew every building every frame).
- The style of the features takes the texels its layer reads: 48 bytes a feature for lines, 96 for circles, 80 for
  extrusions, 16 for fills (128 for all before).
- The symbol layers keep their tables from one set of labels to the next while they fit (two textures were created
  and deleted at each update, several times a second while the map moves).
- 3D Tiles: a mesh used by several nodes of a tile is read once, its texture coordinates and triangles shared by its
  instances; an image used by several primitives is handed over and decoded once, and uploaded once (on the main
  thread, or when the decoding workers give the same bitmap); the selection of the tiles reuses its buffers from frame
  to frame.
- Fill and extrusion layers: a polygon whose rings start before the previous polygon's end takes only those after it
  (no ring shared by two polygons): malformed offsets cost no more than the rings there are.
- Ground layers: `ISARD_CIRCUMFERENCE`, the body's circumference in metres (`ISARD_EARTH` still works).
- The basemap's labels are shaped once per vector tile while it is kept: as the view moves, only the labels of the
  tiles coming into view are shaped (an update of 36 tiles of 150 labels after a pan of one column: 55 ms → 11 ms on
  the main thread), the others reused as they were.
- The Terrarium and Terrain-RGB relief is decoded and the equirectangular rasters are reprojected by the vector
  basemap's workers (OffscreenCanvas), off the main thread; in the page with `workers: false`.
- The glyph atlas sent again (a new engine, more pages) is sent down to the last glyph of each page only.
- Equirectangular rasters are reprojected as any other grid (each tile planned in the page through a mesh of 17 × 17
  points, sampled in a worker), their colors interpolated between source rows as along them.

### Added

- `basemapTileSize`: the texture size of the vector basemap's tiles (default 512; 256 for a quarter of the drawing,
  uploads and GPU memory, lines a little softer).
- Data in other CRSs, reprojected into the map (no new view projection): built-in EPSG:4326, EPSG:3857, Lambert-93
  (EPSG:2154), the CC zones (EPSG:3942 to 3950) and the UTM zones of WGS 84 and ETRS89, within 0.1 mm of PROJ; any
  other through an object with `forward` and `inverse` such as `proj4('EPSG:…')`, directly or named by `registerCrs`;
  `getCrs`, `lambertConformalConic`, `transverseMercator`.
- Rasters in another tile grid: `addRaster({ url, grid: { crs, matrices, bounds } })` for the tile matrices of a WMTS
  in any CRS, or a grid without matrices for a WMS asked for each tile's `{bbox}` in its CRS; reprojected by the map's
  workers through a mesh of control points, without seams (PLAN IGN from Lambert-93 matches its Web Mercator tiles to
  within 0.06 pixel). `wmtsGrid` and `parseWmtsGrid` read the grid of a layer from WMTS capabilities.
- Géoplateforme: `geoplateformeWmts(layer, { matrixSet: '2154_10cm_6_20' })` for its Lambert-93 layers (PLAN IGN,
  orthophotos, cadastre…), `geoplateformeWms(layers, { crs: 'EPSG:2154' })`, `geoplateformeWfs(…, { srsName })`.
- GeoJSON in another CRS: the feature layers reproject a collection whose `crs` member names one (a WFS's output in
  EPSG:2154); `reproject(data, crs)` for the others.
- `parseKml`, `parseGpx`, `parseTopoJson`: KML (placemarks, MultiGeometry, gx:Track, extended data, style colors), GPX
  (waypoints, routes, tracks with altitudes and times) and TopoJSON as GeoJSON, with their own XML reader (no
  `DOMParser`: in workers too), each a module of its own.
- The Lambert-93 example: PLAN IGN reprojected from Lambert-93, the arrondissements of Paris from a WFS in EPSG:2154, a
  GPX file.

### Fixed

- Picking in relief: lines, circles and networks hidden by a hill (or by extruded blocks drawn before them) are no
  longer picked: the ground's depth is drawn into the picking pass and the layers are tested against it as on screen.
- Each frame starts from the full GL state (depth and stencil writes, scissor, tests, blending), whatever a layer or a
  picking pass left.

## [0.2.1] - 2026-10-18

### Changed

- A mouse moving over a map with no `hover` nor `hoverfeature` listener draws nothing (it drew a frame per move);
  the position under the pointer is computed only for `hover` listeners.
- Vector basemap workers: each keeps its share of the pool's decoded tiles (96 in all, instead of 96 each); an opaque
  tile is moved out of its canvas instead of being copied; their canvases are reused. Images no longer used (evicted
  source tiles of equirectangular rasters and of a style's raster layers, a style's sprite) are freed at once.
- The pointer's position no longer reads the layout at every move; the Terrarium and Terrain-RGB relief decodes
  faster.
- `RasterLayer.setStyle(opacity, saturation)` is deprecated: `setStyle({ opacity, saturation })`, either value alone
  (the positional form still works, and still sets the saturation back to 1 when it is not given).

### Added

- `tiles3d: 'preload'`: the engine with 3D Tiles downloaded and compiled once the map is idle, for its first 3D Tiles
  layer; the map is rebuilt on it in a task of its own.
- `RasterLayer.setStyle({ opacity, saturation })` (`RasterStyle`), either value alone.
- NASA's relief of the Moon and Mars is credited by the attribution control (`terrain: true` there).

### Fixed

- A WebGL context restored while the engine with 3D Tiles loads, or after it failed to, no longer throws: the 3D
  Tiles layers wait for it, the others are created again; a layer that fails to be created again is reported and the
  others are created. Buildings linked to a network above them keep the link after a context loss or the move onto
  the engine with 3D Tiles.
- A destroyed map stays destroyed when its context comes back (no engine rebuilt, no tiles fetched), and glyphs
  arriving after `destroy` no longer reach the freed engine.
- An equirectangular raster with a `minZoom` has no holes at its first levels.
- The hover picking stops polling when the engine cannot pick, and gives up an answer that never comes.
- `VectorTiles` no longer changes the style object it is given; `destroy()` removes its raster and label layers
  from the map, and the map forgets it and a removed labels layer.
- An unknown basemap name throws `isard: unknown basemap '…'` (it failed on an undefined); a `'terrarium'` or
  `'mapbox'` relief given an image service or a `{bbox}` URL throws instead of fetching the template, and every
  `{z}`, `{x}`, `{y}` of its URL is replaced.
- A layer removed twice is removed once from the engine.
- Values that are not numbers or out of range no longer stop the engine: a minimum zoom above the maximum, a pitch
  limit, camera, size or pick radius that is not a number (ignored); an infinite point in a circle, line or network
  layer (left out); index arrays of lines, fills and labels pointing past their data.
- A 3D Tiles glb reusing one accessor in many primitives, or a tileset grafting itself, is an error instead of using
  up the memory; a texture of the wrong size or format is left out instead of drawing black.
- More features than the GPU's textures hold throw an error instead of drawing black; a failed restyle or relabel
  keeps the layer drawable.
- The relief's altitudes near the antimeridian are read on the right side of it; the RAF20 geoid is applied only when
  asked (`geoid: true`) and only on the Earth.
- Tiles of a page's loader at another size are resized; lines and buildings of translucent colors no longer darken
  where their pieces overlap.
- Browsing over a regional raster source no longer remembers every missing tile; 3D Tiles siblings are no longer
  prefetched near the memory budget, only to be unloaded again.

## [0.2.0] - 2026-10-18

### Changed

- The package is renamed from `@ign-junn/isard` to `isard` (`npm install isard`, `import { GeoMap } from 'isard'`);
  `@ign-junn/isard` is deprecated. The project is independent of the IGN; the Géoplateforme's data stays supported, as
  one source among others.
- The default basemap is OpenFreeMap's Positron (`'osm-positron'`: OpenStreetMap data, worldwide, free, no key), with
  `'osm-liberty'` and `'osm-bright'`. The Géoplateforme's basemaps are named `'ign-plan'`, `'ign-plan-grey'`,
  `'ign-ortho'`, `'ign-plan-vector'` and `'ign-plan-grey-vector'`; their former names (`LegacyBasemap`) are deprecated,
  still accepted with a warning. `vectorTiles()` takes Positron by default (`OPENFREEMAP_STYLES`).
- No IGN hillshade by default (`hillshade` defaults to 0).
- `terrain: true` on the Earth is the worldwide Terrain Tiles of AWS's open data registry (Terrarium PNGs decoded in
  the page, the sea floor at sea level); the IGN's model is `terrain: 'ign'` (or `{ model: 'ign' }`), and only it is
  raised by the RAF20 geoid by default (`geoid` defaults to false for the other models). The Earth's relief range is
  its dry land, -450 to 8900 m (the prisms of draped fills reach above Everest); the Moon's relief starts at level 3.
- Labels use OpenFreeMap's fonts by default (`GLYPHS_URL`, `DEFAULT_FONT`: Noto Sans Regular, Bold, Italic); a vector
  basemap's labels take the glyphs of its style.
- The attribution control credits the sources in use, following them: OpenFreeMap, OpenMapTiles and OpenStreetMap,
  the IGN only for the Géoplateforme's data, the Terrain Tiles (`OPENFREEMAP_ATTRIBUTION`, `IGN_ATTRIBUTION`,
  `TERRAIN_TILES_ATTRIBUTION`; `DEFAULT_ATTRIBUTION` deprecated).
- Licence: © 2026 Kevin Graff.
- Fewer GPU readbacks (zoom anchored on the relief from the CPU), labels placed only when something moved, layers
  out of view not drawn, an LRU for raster tiles.
- The vector basemap and the vector tiles of a map share one pool of workers and their decoded tiles; raster, vector
  and 3D Tiles near the center of the view are fetched first (fetch priority).
- Circles and fills drawn by the squares in view only.
- The package ships its modules as they are (an application's bundler keeps what it uses), the workers and the
  engine next to them; releases are published from the Release workflow, with provenance.
- A map without 3D Tiles downloads a third less WebAssembly: maps load the engine without 3D Tiles
  (`isard_core_bg.wasm`, 220 KB gzipped instead of 330 KB) and the full one for their first 3D Tiles layer only
  (`tiles3d: true` to load it from the start, `coreWasmUrl` for bundlers). Given `wasmUrl` alone, a map loads the full
  engine from the start, as before.

### Added

- The Géoplateforme's data in one call: `geoplateformeWmts`, `geoplateformeWms` (raster options of any of its layers,
  crediting the IGN) and `geoplateformeWfs` (its features as GeoJSON); a guide page, "Géoplateforme (IGN) data".
- `RasterOptions.attribution`: a raster's credits, shown while it is on the map; `VectorTilesOptions.attribution`.
- Relief tiles of PNG encodings: `terrain.encoding`, `'terrarium'` or `'mapbox'` (Terrain-RGB), decoded in the page.
- Vector basemaps: the raster layers of a style (its shaded relief), extrusions drawn flat, `line-gap-width`, text
  sizes of zoom expressions; a text written over its icon (a road shield's number) is left out, icons not being drawn.
- 3D Tiles: implicit tiling (quadtree and octree, binary or JSON subtrees), several contents per tile, sparse and
  zero-filled accessors, `texCoord` sets, content recognized by its bytes; horizon culling on the globe.
- Style expressions of vector basemaps: arithmetic, `format`, conversions, `coalesce`, `length`, `at`… (an unknown
  operator is warned about once and evaluates to `null`).
- Every CSS color wherever a color is given (`#rgb`, `rgb()`, `hsl()`, named colors).
- Exported types used by the API: `AnimationOptions`, `FlyToOptions`, `AtmosphereOptions`, `DecoderUrls`,
  `LabelCandidate`, `Json`, `TileKey`; an API reference in the documentation.
- `hoverfeature`: what is under the pointer, picked without stalling the GPU (`hoverPicking` for its radius and
  layers); `PickResult`, `FeatureHit`, `MapHoverFeatureEvent` exported.
- Labels never run out of glyph space: the atlas grows into pages.
- Keyboard navigation (arrows, +/-, Shift to rotate and pitch, 0 to reset), `keyboard` and `ariaLabel` options, a
  focusable map with a visible focus.
- Maps of other bodies than the Earth: the `body` option, `'moon'` (a sphere of 1 737 400 m, no atmosphere) or any
  ellipsoid (`BodyOptions`: radius, flattening, atmosphere, color); the metres of the camera, relief, buildings and
  3D Tiles follow it. Off the Earth, none of the Géoplateforme defaults (basemap, hillshade, IGN relief, geoid, credits)
  and a black background; `AttributionControl` without the IGN credits. A `moon` example (NASA's LRO mosaic).
- Mars: `body: 'mars'` (a sphere of its equatorial radius, 3 396 190 m, for the planetocentric latitudes of its data)
  with a thin dusty halo. The halo is the body's: `BodyOptions.atmosphere` takes a CSS color (its alpha the strength)
  besides true (the Earth's blue) and false. A `mars` example (the Viking colour mosaic of NASA's Mars Trek).
- Raster tiles in longitudes and latitudes (`grid: 'equirectangular'`, the grid of NASA's Trek and of WorldCRS84Quad),
  reprojected in the page into Web Mercator tiles.
- Relief of the Moon and Mars: `terrain: true` there takes NASA's terrain models from the image services of its Trek
  (LOLA, 237 m; MOLA, 463 m), asked for raw floats in the body's Mercator. `terrain.url` takes an ArcGIS image service
  (`…/ImageServer`) on any body, and `{bbox}` is in the body's Mercator metres. `BodyOptions.relief` (its lowest and
  highest ground) bounds what the relief may raise into view, the prisms of draped fills, the no-data and the horizon;
  the relief starts at a coarser level on a body of a larger relief for its size (3 on the Moon and Mars). The
  `moon` and `mars` examples have relief and pitched views (Tycho, Copernicus, Olympus Mons, Valles Marineris).

### Fixed

- Layers whose first level is coarse for the view (the relief of the Moon and Mars) load under a pitched camera on the
  globe: the tile under the view center no longer measures too small to refine to it.
- A listener that throws no longer stops the map from drawing; a failed engine download can be retried.
- Workers that fail to load reject their requests with an explanation instead of leaving them pending.
- 3D Tiles content and network arrays that are malformed are errors instead of a crash of the engine; a tileset whose
  root fails no longer prevents `idle`, and is retried.
- Negative integer properties of vector tiles; vector tiles spread evenly over the workers.
- Destroying a map stops its downloads and workers and frees its GPU memory; the device pixel ratio is followed.
- Lines, circles, labels and networks no longer jitter at high zoom over large layers.
- Circles and labels past the horizon of the globe are hidden instead of showing through it.

### Migrating from @ign-junn/isard 0.1.1

- The package: `npm install isard`, `import … from 'isard'` (instead of `@ign-junn/isard`).
- The basemaps: the default is `'osm-positron'` (OpenFreeMap), no longer PLAN.IGN; the Géoplateforme's are
  `'ign-plan'`, `'ign-plan-grey'`, `'ign-ortho'`, `'ign-plan-vector'`, `'ign-plan-grey-vector'` (the former names
  still work, with a warning). `basemap: 'ign-plan-grey'` brings back the former default (`'plan-grey'`).
- The hillshade: `setBasemap(basemap)` and the `hillshade` option default to 0 (0.4 before): pass `0.4` to keep the
  IGN hillshade.
- The relief: `terrain: { exaggeration }` without `url` (and `terrain: true`) is now the worldwide Terrain Tiles;
  `terrain: 'ign'` or `{ model: 'ign' }` for the IGN's model. A custom `terrain.url` no longer gets the RAF20 geoid by
  default: add `geoid: true` to keep it.
- The credits: `AttributionControl` shows those of the sources in use (OpenFreeMap and OpenStreetMap, the IGN only
  for its data, the Terrain Tiles, NASA); `DEFAULT_ATTRIBUTION` is deprecated (`IGN_ATTRIBUTION`); credit your own
  rasters with `RasterOptions.attribution`, other data with `customAttribution`.

## [0.1.1] - 2026-10-16

### Fixed

- Vector basemaps: the style's sprite is downloaded once, and only for the layers drawing fill patterns (it was by
  every worker of every renderer); a vector tile always goes to the same worker, which keeps it decoded for all the
  raster tiles drawn from it.

## [0.1.0] - 2026-10-16

First published version.

### Added

- `GeoMap`: Géoplateforme basemaps (PLAN.IGN raster or vector, ortho), hillshade and relief (RGE ALTI, exaggeration,
  geoid optional), globe and Web Mercator, camera of MapLibre's conventions (`easeTo`, `flyTo`, pitch up to 85 with a
  sky and ground fog), events (`move`, `moveend`, `hover` once per frame, `click`, `idle`…), picking within a radius.
- Layers: rasters (fetched or drawn by the page), networks colored by a value per node, GeoJSON lines, circles, fills
  (on the relief at any size) and labels (Géoplateforme fonts, shared collisions), buildings (values, or a network's
  times), ground shaders (the application's GLSL over the ground), 3D Tiles (b3dm, glb, Draco, meshopt, KTX2).
- Vector basemaps from MapLibre styles, drawn in workers into the raster pool, their labels above the other layers.
- Markers, popups, navigation and attribution controls.
