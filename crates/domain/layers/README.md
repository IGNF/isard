# isard-layers

> **The data types the map displays, and their sources.** What to show and by which rules; the engine
> (`isard-graphic-engine`) draws them. Pure Rust: no GPU, no browser, no I/O of its own; it downloads through the
> `Fetch` port and prepares tiles for the `Tasks` port of `isard-system`.

```sh
cargo test -p isard-layers      # the unit tests, the MVT reader against @mapbox/vector-tile (tests/mvt.rs), the style
                                # against MapLibre's (tests/maplibre_style.rs), a tile's styles (tests/vector_tile_styles.rs),
                                # a tile's geometry (tests/vector_tile_geometry.rs), the model instances (tests/models.rs); the
                                # model files' tasks inline (city::models::file)
cargo test -p isard-layers --features tiles3d   # without the features `instanced` and `draco`, as the web engine builds it;
                                                # + tests/tiles3d_tileset.rs: real tilesets read against their
                                                # characterization (tests/fixtures/tileset-read.json); tests/tiles3d_selection.rs:
                                                # what the streaming selects against the selection recorded
                                                # (tests/fixtures/tiles3d-selection.json)
cargo test -p isard-layers --all-features       # + tests/tiles3d_contents.rs: the 3D Tiles contents against their
                                                # characterization (tests/fixtures/tiles3d-contents.json)
cargo bench -p isard-layers     # what reading and styling a city's, a mountain's and the world's tile costs
cargo bench -p isard-layers --features instanced,sog --bench tiles3d   # what reading a 3D tile's content and a tileset, and streaming a tileset, cost
```

| Module | |
|---|---|
| `mvt` | a Mapbox Vector Tile (MVT 2.1) read into columns, the one reader of isard: the SDK's workers through the vector tiles module (`isard_vector_tiles_bg.wasm`, `bindings/vector-tiles`), the native application and the LiDAR HD index alike |
| `vector_tiles::styles` | the styles of a tile's features as `vectors()` draws them, style layer after style layer (its filter at the whole zooms the tile is drawn over, overzoom, the 3D buildings' places left out, the landmarks), for the workers and the native application alike |
| `vector_tiles::geometry` | a tile's styled features cut to the tile in Mercator (`cut_tile`: polygons ring by ring with their roofs, lines simplified, circles, backgrounds; past the source's deepest level from its tile there: overzoom, `vector_tiles::source`), then made ready for the GPU (`mesh_of`: fills triangulated sublayer by sublayer, lines in pieces, buildings extruded by `city::extrusion`) |
| `vector_tiles::source` | the source's tiles as the quadtree `graphic-engine::streaming` traverses (`VectorTileSource`: four children a tile down to the deepest level, each level with content, a level's error its size over 724 pixels; a tile's key, level, column and row, those of `isard_map::ground::pyramid`), `source_tile` (the source tile a tile is cut from), and a tile past the source's deepest level cut from its tile there (overzoom) |
| `vector_tiles::source_tiles` | the source tiles a worker keeps for its tasks, by URL, and what several tasks read of them (`SourceTile`, `SourceTiles`: the least recently read let go past the worker's share) |
| `vector_tiles::pick` | a picked feature of a vector tile read alone from its source tile's MVT bytes, kept once per source tile on the engine's side (as MapLibre does): its properties, its style layer and source layer; no copy of the properties kept per tile |
| `vector_tiles::layer` | a layer's style as the application changed it, and what each change asks of its tiles (rules, styles, a new cut); from a loaded style, the style layers it draws (`drawn_layers`) and its labels (`labels_of_style`); the same style as their tasks read it, broadcast once to the workers (`TaskStyle`) |
| `vector_tiles::rules` | the rules a vector layer draws its style layers by (`isard-data::style::layer::LayerRule`), and which of its lines glow at night (`is_street`) |
| `vector_tiles::task` | a tile asked of the `Tasks` port (`isard-system`): its input, the one function the workers and the native threads run, the tile read, styled, cut, made ready for the GPU and packed (`run`, `download_and_run` through `Fetch`), and its result in one buffer of 8-byte words, read by the engine without a copy (`pack`, `Packed`) |
| `vector_tiles::regrid` | a vector tile of another grid (Lambert-93, a polar grid, WorldCRS84Quad) recomposed into a Mercator tile: the source tiles it overlaps, their features reprojected and cut to it (`graphic-engine::scene::clip`); for the workers' regrid module (`isard_regrid_bg.wasm`, `bindings/regrid`) and the native tile task alike |
| `mvt::writer` | a recomposed tile written back as MVT bytes, so the workers' cache, picks and restyles read it as any other tile |
| `vector_tiles::style_layers` | a layer's style layers in its tiles: their translation on the ground (`*-translate`), their patterns' origin, their features' and parts' ranges |
| `vector_tiles::api` | the vector layer of the public API, declared for wasm-facade (never compiled; generates `generated/cartography/vectors.ts`) |
| `imagery::klv` | a drone or aircraft video's KLV metadata (MISB ST 0601) read from an MPEG-TS stream or packets alone, and each packet's camera as a projector throws the frame; checked against MISB ST 0601.8's example and `tests/fixtures/klv.json` |
| `imagery::panorama` | a street-level panorama's place, frame and cameras (intrinsics, radial distortion), each camera's matrix from a view's local frame; its frame turned to true north by `isard-geodesy::orientation` (`tests/fixtures/panoramas.json`) |
| `imagery::projector` | a camera an image is thrown from (`ProjectorCamera`, as the page gives it), its axes and its view, on `isard-map::camera::observer` |
| `relief` | the relief, what it is: the levels it shows at on each body (`terrain_levels`), the geoid asked on the Earth only (`terrain_geoid`), the altitude under a point the camera reads, exaggerated (`Exaggerated`, `isard_map::ground::ReliefAltitude`) |
| `relief::api` | the relief of the public API (`setTerrain`, `elevationAt`, the terrain options), declared for wasm-facade (never compiled; generates `generated/map.ts` and `generated/types.ts`) |
| `relief::altitudes` | an elevation tile's altitudes made ready: an image service's mask, the server's no-data marked and filled (nearest altitude served, else the nearest ancestor kept), raised to the ellipsoid by the geoid (`to_ellipsoid`, bench `relief`); checked against `tests/fixtures/geoid.json` and `relief-altitudes.json` |
| `relief::layer` | the relief as a raster layer of altitudes (`ReliefLayer`), made from `setTerrain`'s options (`set_terrain`); then each tile's altitudes: the relief its raster layer asks (`Relief`, an `AltitudeSource`), its sources (`Source`, `Altitudes`), what they download through the raster's host (`Downloads`), the no-data marked, the geoid height added; and its tiles as the streaming walks them (`tiles`: three levels coarser than an image's, `REFINE_PIXELS`) |
| `city::tiles3d::api` | the 3D Tiles layer of the public API (`map.addTiles3d`: its options, `setStyle`, `refine`, `bounds`), declared for wasm-facade and never compiled: the SDK's `generated/city/tiles3d.ts` is generated from it, over its hand-written base `city/tiles3d.ts` |
| `tile_template` | a tile's URL from its source's template (`tile_url`: `{z}`, `{x}`, `{y}`, `{bbox}`; a file's, `pmtiles://<file>` or `mbtiles://<file>`, named `<file>/{z}/{x}/{y}`), its Mercator box in metres of its body (`bbox`) |
| `xyz::basemaps` | the map's basemaps by name, raster or vector: the sea's color under each, read from their data (`geoplateforme::Basemap::sea`, the third of a vector basemap's entry in `data/vector-styles.json`), and the names they had before (`renamed`) |
| `xyz::api` | the raster layer of the public API (`map.addRaster`: its options, `setStyle`, `setMask`), declared for wasm-facade and never compiled: the SDK's `generated/cartography/raster.ts` is generated from it, over its hand-written base `cartography/raster.ts` |
| `xyz::download` | a tile's bytes through the `Fetch` port (`isard-system`): its timeouts, two quick retries on an error status, and the tile read from its file when its URL names an archive (`download_or_read`) |
| `xyz::archive` (`pmtiles`, `mbtiles`) | a tile of a `PMTiles` v3 archive or an `MBTiles` file (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`) read in place by range requests, what was read kept per thread; `tile` and `describe` (type, zooms, metadata); the SDK's archives module (`bindings/archives`) |
| `xyz::tile_matrix_set` | the levels a raster is served in (`TileMatrixSet`, `TileMatrix`), read from a WMTS's capabilities (`from_wmts`: scale denominators and top-left corners) or from OGC's JSON (`from_ogc_json`), cut to a tileset's limits (`limited_to`); one reader for WMTS and OGC API, the SDK's `parseWmtsGrid`, `parseTileMatrixSet`, `ogcTiles` through the services module, checked against `tests/fixtures/tile-matrix-sets.json` |
| `xyz::tiles` | a raster source's tiles without a network (`RasterTiles`): its tree streamed by the view, its pool in the GPU's memory, the tiles the ground draws it over, the relief's altitudes handed to their copy on the CPU |
| `xyz::host` | what loading a raster's tiles asks of the application (`RasterHost`: the requests, the decoded images, the tiles an application draws itself), a request and its timeouts, why a tile could not be had (`FetchFailure`), what it holds once arrived (`Pixels`), where altitudes come from in place of images (`AltitudeSource`); `xyz::native` (feature `native`): isard's own host natively, the files it reads in place (archives, NITF, COG) |
| `xyz::layer` | a raster layer (`RasterLayer`): its tiles asked of its host, each downloaded in a few attempts (an image fetched and decoded, a tile of another grid as the mosaic of its source images, altitudes as their source gives them) and asked again later when refused, taken as they arrive, copied into its pool within the frame's upload time, its masks (`xyz::mask`); drawn by the ground (`GroundSource`), read as the relief (`relief::layer`: the relief made from `setTerrain`'s options) |
| `xyz::blank` | a server's blank tiles (a 200 where it has no data), recognized from their bytes or from a white run along their edges: the Géoplateforme's known |
| `xyz::grid`, `xyz::file_grid`, `xyz::source_images` | a raster's source in another grid (`Grid`): its tiles planned as they are asked, its grid read from its file with its first tile (a COG), the decoded source images kept for the neighbouring tiles |
| `xyz::reprojection` | a raster in another tile grid planned into Web Mercator tiles: a mesh of 17 × 17 points a tile projected into the source's CRS, the source level and the source tiles it spans; the drawing reads only the plan |
| `xyz::cog` | a Cloud-Optimized `GeoTIFF` as a source of tiles in its own grid: its head read once by range requests, its levels the grid's matrices, each tile a range of the file (`cog://<file>/<level>/<column>/<row>`) |
| `xyz::nitf` | a NITF file's images on the map (`map.addNitf`): each image a raster layer in a grid of its own, placed by its four corners and reprojected, its tiles made from the blocks they cover |
| `xyz::caps` | the polar caps of a raster layer, past Web Mercator's last latitude (85.05°): each pole's image an azimuthal view drawn from the layer's grid and laid on a disc of the globe |
| `xyz::kept` | values made once and kept (`Kept`: a file's head, a COG's grid, a decoded source image): whoever asks for a value being made waits for it, and all follow one rule when it fails |
| `maplibre_style::load` | a style loaded as a vector basemap reads it: fetched through the `Fetch` port (`isard-system`) or given as text, its first vector source resolved, its raster sources, only the layers of those sources kept |
| `maplibre_style::sprites` | a style's sprites: where their files are, loaded through the `Fetch` port and decoded by the host (`load_sprites`; loaded again, `update_sprites`; those missing, `missing_sprites`), their images cut into the map's icon atlas the first time a label or a pattern shows one (`Sprites`) |
| `maplibre_style::rule` | a style layer read as the rule a vector layer draws it by (`LayerRule`): what it draws, its zoom range and the values that follow the zoom as curves |
| `maplibre_style` | a MapLibre style's layers, their expressions, legacy functions and filters compiled once and evaluated as MapLibre evaluates them, translated into the style of each feature's primitive (`isard-data::style`) |
| `maplibre_style::known_styles` | the vector styles isard knows by name and the basemaps by name, read from `data/vector-styles.json` (also their credits; the SDK's `generated/cartography/vectortiles/styles.ts` is generated from it) |
| `data/` | `vector-styles.json` (the known styles, their credits, the basemaps by name), and the fixtures of `tests/maplibre_style_rules.rs` and `maplibre_style_load.rs` (`vector-layer-rules.json`, `vector-style-sources.json`); `tiles3d/` the 3D Tiles contents of `tests/tiles3d_contents.rs`, and in `tiles3d/tilesets/` the real tilesets of `tests/tiles3d_tileset.rs`, a folder each mirroring its server (the IGN's Bâtiments 3D root and one of its external tilesets, Licence Ouverte; the Lille photomesh of the Métropole Européenne de Lille, Licence Ouverte 2.0; `CesiumGS`'s `3d-tiles-samples` sparse implicit quadtree and octree) |
| `city` | which buildings are landmarks (a point of interest in them, and their parts), the roof OpenStreetMap's `roof:shape` says, the buildings extruded with their roofs (`city::extrusion`) |
| `city::models` | a model layer without its mesh (`ModelLayer`): its instances, their paths, the clip of its animations, its glow and its highlight; where each instance is placed for the vertex shader (`instance_data`, packed by `isard_graphic_engine::renderer::models`) and those a view shows (`visible`, with `isard-map`'s `camera::View`) |
| `city::models::paths` | an instance's path: its points at their times, where it stands and heads at the map's time, turning smoothly at its points |
| `city::models::file` | a model's file loaded through the `Tasks` port (`ModelFiles`: one task per layer, cancelled with it or with the map, forgotten once arrived), its format (`ModelFormat`: glb or COLLADA, written with the URL in the task's input and read back by `read_task_input`) and its task (`download_and_decode`: the bytes through the `Fetch` port, a glb read by the graphic engine, `Mesh::from_glb`, a COLLADA document by `formats::collada` with its textures downloaded through `Fetch` next to it, turned z-up, handed over as `Mesh::to_words`); it opens no file |
| `lidar` (feature `lidar`, + `laz`, `brotli`) | a point cloud's formats without the GPU: the LAS header and its records (`las`), the LAZ decompression of a chunk (`laz`), the COPC info and hierarchy pages (`copc`), EPT and Potree 2.0 and 1.x hierarchies (`ept`, `potree`, `potree1`), a node's points to the GPU's vertices (`points`), the file's CRS to ECEF through a grid of positions (`frame`), the files of a cloud cut in tiles (`files`: a VPC, LiDAR HD's index), the default classes and ramp of the altitudes (`style`), the streaming's source (`source`: a cloud's files, their heads, hierarchy pages and nodes as one tree for `graphic-engine::streaming`, LiDAR HD's index as a quadtree of tiles above them); its data in `data/lidar/` (and the fixtures of `tests/lidar_decode.rs`, `tests/lidar_selection.rs` and `tests/lidar_point_draws.rs`); the layer (`layer`), its requests and what they gave read and uploaded (`layer::requests`), its draw list (`layer::draw`: the points as quads, a slot of uniforms a node, numbered for the picking) |
| `feature_layers::api` | the feature layers of the public API (`addLines`, `addCircles`, `addFills`: `FeatureLayer`, `FeatureLayerData`, `FeatureFile`, `followWfs`), declared for wasm-facade and never compiled: the SDK's `generated/data/features.ts` is generated from it, over its hand-written base `data/features.ts`, and `generated/data/files.ts`, a module of its own because the decoding workers read it without the map's types |
| `feature_layers::identities` | what a style's expressions read of a layer's features beside their properties: their geometry's type and their id, given by the page only for a style that reads them |
| `defense::tactical` | a military plan's tactical graphics (`tacticalGraphic`): a symbol code read in letters (MIL-STD-2525C) or digits (2525D and E, APP-6D and E), its lines, arrows, areas and labels from its control points, as GeoJSON |
| `defense::symbol_images` | the military symbols' images on the map: the contract "SIDC → image" a provider fulfils (`SymbolImageProvider`: milsymbol on the web; natively isard's own symbols, `symbols::DrawnSymbols`, or the application's), each image asked once (`SymbolImages`), its name among the map's images, the size asked and the icon's offset |
| `defense::symbols` | a military symbol drawn as an image from its code (`symbols::image`, feature `military-symbols`): MIL-STD-2525C's letters or MIL-STD-2525D and APP-6D's digits read (`defense::sidc`, shared with the tactical graphics), the frame, icon, modifiers and affiliation letter chosen in the tables written from milsymbol (`data/defense/`), its fields placed around the frame (`symbols::amplifiers`), laid out, filled and stroked on `tiny-skia`; see [Military symbols](#military-symbols) |
| `networks` | a network the map displays (`addNetwork`): its edges checked, its costs, width factors and default ramp as uploaded |
| `networks::style` | how a network is drawn (`NetworkStyle`) |
| `networks::levels` | a network's levels of detail: its lines simplified to half a pixel at a few zooms, the level drawn at a zoom |
| `networks::layer` | the network layer without a GPU: its tables (values, edges, costs, width factors, ramp), its pieces in view, its lines and halo listed each frame, the halo as a heat map where the backend draws into half floats |
| `city::models::api` | the model layer of the public API (`map.addModels`), declared for wasm-facade and never compiled: the SDK's `generated/city/models.ts` is generated from it |
| `city::tiles3d::tileset` (feature `tiles3d`) | a tileset (`tileset.json`, an external tileset) read into plain tiles, each before its children: bounding sphere and oriented box, geometric error, refinement, the URIs of its contents resolved against the tileset (a signed URL's query kept) and their kind by extension, transform, glTF up axis, depth; what a grafted tileset's root takes from its parent tile (`Inherited`); the tiles kept by `source` |
| `city::tiles3d::source` (feature `tiles3d`) | the tiles of a tileset as the tree `graphic-engine::streaming` traverses (`Tiles3dSource`, a `Source`): the tiles read by their key, its volume in f64 for `isard-map`'s `camera::volumes`, its contents, transform, depth; the root tileset, an external tileset and an implicit subtree the content of a node, read into its children (`read`, a subtree in memory without a download: `expandable`), a tileset grafting itself and past `MAX_TILES` refused; an external tileset or a subtree long out of view let go (`forget`) |
| `layered_map` | a map with what its layers share (`LayeredMap`: the map of `isard-map` and the state naming this crate's layers and the analyses; the map's time given to the layers that follow it, `set_time`), its frame, step by step, once for every host (`frame`), what a renderer holds of it (`view`), the probes and the picking pass (`probes_and_picking`), the host its layers report to (`host`) |
| `layered_map::view` | a map as a renderer shows it, the same for every host (`MapView`): the map, the renderer on the host's backend, the backdrop, the targets, the depth copy, the labels' placement, the probes, the shadows, the swipe, and what a frame prepares beside the layers (the targets, the shadows, the analyses) |
| `layered_map::feature_tables` | the feature tables of a map's layer, whatever its kind (`with_features`): what `styleFeatures` and `setFeatureValues` write into |
| `layered_map::frame` | a map's frame, written once: `ViewFrame` (`run`: the steps in their order; `draw_view`: a view drawn), what each step does to the map and its layers, the layers prepared in their order from the bottom up (`LayerPreparation`), the scene assembled for the renderer |
| `layered_map::view_host` | `ViewHost`, the port through which the frame asks a host what the host alone knows (where the frame goes, its clock and wake-ups, its own layers, effects and images); `OwnLayers`, the port of a host drawing layers itself |
| `city::tiles3d::volume` | the bounding volumes of a tile (sphere, box, region) read into a bounding sphere and an oriented box in the east-north-up frame at its center (`Bounds`, none past 10 km), and halved for implicit tiling |
| `city::tiles3d::implicit` | implicit tiling (3D Tiles 1.1 and `3DTILES_implicit_tiling`, quadtree and octree): a placeholder tile whose content is its subtree file, expanded from that file (binary or JSON, availability bits in Morton order) a few levels at a time, the deeper ones behind placeholders that expand from the subtree in memory |
| `city::tiles3d::content` | a 3D tile's content read into the meshes, points and splats the engine uploads: b3dm, pnts and glb always, i3dm and cmpt with `instanced`, SOG files with `sog`, Draco geometry with `draco`; positions in ECEF as f32 around an anchor, every size and offset checked (a malformed tile is an error, never a panic); the glTF itself is read by `isard-graphic-engine::formats::gltf`, SOG by `formats::sog` |
| `city::tiles3d::metadata` | the properties of a tile's features (`EXT_mesh_features`, `EXT_structural_metadata`, a b3dm's batch table), as `isard_data::features::PropertyValue` |
| `city::tiles3d::style` | how its tiles are refined and drawn (`Tiles3dStyle`): declared for the public API, read from the page's object, made into the numbers the graphic engine draws (`drawn`) |
| `city::tiles3d::layer` (`requests`, `draw`, `dated`) | the 3D Tiles layer without a GPU (`Tiles3dLayer`): its tiles streamed, loaded (`requests`) and listed each frame (`draw`: the tiles in order, the stand-ins by level, a slot of uniforms a tile, their splats' sort and projection dispatched), its features' colors; its features shown at the map's time only (`set_feature_time`), by the dates in their properties, a tile colored again when the time crosses one of them |
| `coordinate_grids` | the MGRS grid (`mgrs`) and a projected CRS's grid (`crs`): a view's lines and labels, made with `isard-geodesy`'s projections and squares; the SDK's `addMgrsGrid` and `addCrsGrid` through a module of its own (`bindings/coordinate-grids`), checked against `tests/fixtures/coordinate-grids.json` |
| `labels::placing` | the symbol layers of a map placed together each frame, the top layer first: a label shows only where none placed before it is; over several frames while the camera moves, in full once it stops |
| `fields::step` (feature `fields`) | the flow layers stepped each frame, whatever draws them: a street wind's square following the view, then the particles of every flow layer that plays |
| `custom` | a layer an application draws with its own WGSL (`addShaderLayer`): placed at an anchor, its vertices in metres east, north and up there, drawn by `isard_graphic_engine::renderer::custom`; its public API in `custom::api` |

## Features

| Feature | What it adds, and why it is a feature |
|---|---|
| `tiles3d` | the 3D Tiles tilesets and contents (`city::tiles3d`): off, the crate holds none of them |
| `instanced` | `.i3dm` and `.cmpt` tiles: the decoding workers' module and the native engine read them; the web engine, which decodes only the tiles it reads without workers, leaves them out (without it they fail with "i3dm and cmpt tiles need the decoding workers") |
| `draco` | a tile's Draco geometry decoded here (`tiles3d::task::decode`): the native engine's; in a browser the Draco module (`isard_draco_bg.wasm`) is loaded apart by the workers |
| `sog` | SOG splats as a tile's content: the SOG module's (`isard_sog_bg.wasm`, loaded apart with the first SOG file) and the native engine's; the web engine leaves out its WebP decoder |
| `military-symbols` | the military symbols drawn from their code (`defense::symbols`): the symbols module's (`bindings/military-symbols`, not in the package yet) and the native applications'; off, the crate holds neither the symbols' tables (2.5 MB) nor `tiny-skia` |

## Military symbols

`defense::symbols::image(sidc, size, fields)` draws a symbol of MIL-STD-2525 or APP-6 as an image (RGBA, its anchor: the
middle of the frame, or the foot of a headquarters' staff, as milsymbol's `getAnchor`). **Why here, when milsymbol
exists**: milsymbol is JavaScript. A native application has no JavaScript engine, and a field terminal works offline
with what it carries; with this module the same symbols are drawn in a browser and natively by the same Rust. On the
web an application may still plug milsymbol through the « SIDC → image » contract (the SDK's `defense/symbols.ts`
asks milsymbol today; this module is not connected to the SDK yet). Natively the module fulfils that contract
itself: `symbols::DrawnSymbols` is a `SymbolImageProvider` of `defense::symbol_images`.

**Where the symbols come from.** milsymbol (MIT) is the free reference: its definitions are not typed again.
`bun scripts/dev/military-symbols.ts` runs the milsymbol the SDK depends on and writes `data/defense/symbols.bin`:
each frame, icon and modifier as shapes ready to fill and stroke, and the tables that choose them from a code. It
then draws 8000 codes at random both ways and stops if the tables do not give what milsymbol draws. The tables are
bytes laid out for one pass (no text parsed at the first symbol: about 1.6 ms natively, then 0.1 ms a symbol,
`cargo bench -p isard-layers --features military-symbols --bench military_symbols`). The icons'
letters (`MP`, an exercise's `X`) are outlines too, `data/defense/glyphs.bin`, written by
`scripts/dev/military-glyphs.py` from Arimo (Apache 2.0, Arial's widths: milsymbol writes in Arial, which is not
free), with the pairs of letters the font brings closer (`PA`, `AT`) as a browser writes them, so that no font engine
or font file is needed. Both notices are beside the data (`LICENSE-milsymbol`,
`LICENSE-Arimo`). When milsymbol's version changes: run the two scripts, then the fixture's
(`bun scripts/test/military-symbols-fixture.ts`).

**The rasterizer** is `tiny-skia` (Skia's path rasterizer in Rust, BSD-3): no rasterizer was in the dependency tree,
and it is the small pure one (no GPU, no system library, no C), the same in WebAssembly and natively, with what an
SVG needs (anti-aliasing, the non-zero rule, miter joins, dashes).

**Drawn in this first increment:**

- MIL-STD-2525C's letter codes of the warfighting scheme (`S`): units, equipment, installations, air, sea surface,
  subsurface, space, special operations (the intelligence, stability operations and emergency schemes are in the
  tables too, not in the recorded reference);
- MIL-STD-2525D and APP-6D's 20-digit codes (version `10`) of the symbol sets air (01), air missile (02), space (05,
  06), land unit (10), land civilian (11), land equipment (15), land installation (20), sea surface (30), subsurface
  (35), mine warfare (36) and activities (40), with their sector 1 and 2 modifiers;
- the frames by affiliation: friend, hostile, neutral, unknown, and pending, assumed friend, suspect, joker, faker,
  the exercise's and the simulation's;
- the status present, and planned or anticipated (dashed frame);
- the echelons, the headquarters' staff, the task force, the feint or dummy, the installation, the mobility and the
  towed arrays;
- the text fields (`fields`, a JSON object by milsymbol's option names: `uniqueDesignation`, `higherFormation`,
  `dtg`, `quantity`, `staffComments`…) on the five lines left and right of the frame, the quantity above it, the
  headquarters element below it and the special headquarters in it, placed and chosen per dimension as milsymbol
  does (`symbols/amplifiers.rs`), in Arimo; the image widens for them by the widths milsymbol counts, its anchor
  the same point of the symbol. A character outside Basic Latin, Latin-1 and `€` takes its room but is not written.

**Not drawn yet** (`image` gives none, never another symbol):

- the direction arrow, and the fields' options beside the texts (`country_flag`, `signature`, `stack`);
- the conditions (damaged, destroyed, full to capacity) of either form;
- MIL-STD-2525E and APP-6E's codes (versions 13 and above), the dismounted individuals (27), the
  signals intelligence and cyberspace sets (50 to 60);
- a function or an entity milsymbol does not know (milsymbol draws a question mark);
- milsymbol's options: APP-6's variants of the few icons that differ from MIL-STD-2525's (the tables are milsymbol's
  default, 2525), the dark and medium colors, a symbol without frame or fill, the outline;
- the tactical points and the weather symbols; the lines and areas are `defense::tactical`'s.

Known difference: an equipment's icon made smaller beside its modifiers, when milsymbol holds it as a scaled group
nested in a list, keeps in milsymbol a line about a pixel wider (1 code in 8000 at random).

## Checked against the reference

`tests/fixtures/military-symbols.json` and `.png` hold what milsymbol draws for 487 codes (312 in letters, 175 in
digits, chosen through the tables so that each frame, echelon and kind of modifier is met) and 16 with fields (each
line of each of milsymbol's layouts), its SVG rasterized by
the tests' Chrome at a size of 100 with Arimo for its letters (the font isard draws: the comparison is of the drawing,
not of two fonts), and 13 codes not drawn yet. Made by `bun scripts/test/military-symbols-fixture.ts`, read by
`tests/defense_symbols.rs`: the size and the anchor exactly, and the pixels where they are: a pixel is compared with
what the other image shows within one pixel around it (two rasterizers do not blend an edge alike), and a symbol
passes with at most 13 pixels left strongly different and 27 faintly. All 503 are within it (9 and 19 at worst); the
13 give none. A second test there draws the codes with a fault made on purpose and requires each to be refused: a
shape of the icon left out (the least leaves 18 pixels), a letter (43), the modifier (100), a fill of another
affiliation's color (508 faint), the frame of another affiliation or status (454 and more, or another size), a field
left out (240) or written on the next line (280). What it
cannot tell from the rasterizers' difference: a fault that changes 13 pixels or fewer at that size, which 3 of the
1 054 shapes of the recorded icons are (4 more are hidden under another).


`tests/fixtures/mvt.json` holds what `@mapbox/vector-tile` (MapLibre GL JS's reader) reads of recorded tiles (Paris
from OpenFreeMap and PLAN IGN, the Alps, the world, a German OGC API, the LiDAR HD index) and of small tiles written
for the edges. It is made by `bun scripts/test/mvt-fixture.ts`, never by hand, and read by `tests/mvt.rs`. A malformed tile is isard's own rule: an error for the whole tile.

`tests/fixtures/maplibre-style.json` holds what `@maplibre/maplibre-gl-style-spec` (MapLibre GL JS's own evaluation)
gives of expressions and filters written for the edges and of the values and filters of recorded styles (Liberty,
Positron, PLAN IGN) on features of recorded tiles. It is made by `bun scripts/test/maplibre-style-fixture.ts` and read
by `tests/maplibre_style.rs`. `tests/fixtures/vector-tile-styles.json` freezes the texels of the features of recorded tiles
(`tests/vector_tile_styles.rs`), and `tests/fixtures/vector-tile-geometry.json` the geometry made of recorded tiles for
the engine (each array's length, a hash of its bytes, its sum), at their level and past it. Both were recorded with an
earlier implementation, in TypeScript, so that a change of the Rust one that changes a map is seen:
`tests/vector_tile_geometry.rs` and the SDK's `packages/typescript/test/cartography/vector-tile-geometry.test.ts` check
that the task gives them again, bit for bit but for one difference they state (the roofs' metres from
`isard-geodesy`).

`tests/fixtures/model-instances.json` freezes what the engine gets for model instances (standing, on paths, across the
antimeridian and at a pole) and the floats, origin, footprint and places it makes of them (the floats in the order of the
instances' blocks, each with its index; `visible` the instances of the blocks a view shows): `tests/models.rs` and the SDK's `packages/typescript/test/city/models.test.ts` check
that both sides give them again.

`isard-layers` depends on `isard-map` for the camera's view (`camera::View`: its frustum, the surface a point stands
on) that culls the model instances; `isard-map` never imports `isard-layers`, so there is no cycle.
