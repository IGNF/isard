/**
 * Size budget of what the package ships, run at the end of `bun run build` (so by the checks too): the gzipped size
 * of the engines, of the package's modules, of the engines' bindings and of the workers, printed, and the build failed
 * if one is over its budget. `bun scripts/build/size.ts` checks the last build again.
 *
 * The budgets are about 5 % above the sizes measured when they were set: a growth is a decision, not an accident. To
 * raise one deliberately, set it to the new gzipped size printed by the build plus about 5 %, in the commit that makes
 * the code bigger, and add a line to its history (the budget raised from, what grew, by how much); update the sizes
 * quoted in the README and the architecture page if they change (`bun run lint` fails past 10 %: `scripts/lint/doc-sizes.ts`).
 *
 *   bun scripts/build/size.ts        the last build checked again
 *
 * Reading the output: a line per budget, its raw size, its gzipped size, the budget and how much of it is used; the
 * package's modules then folder by folder (no budget of their own: where a growth is). `OVER BUDGET` marks a size
 * past its budget, and the build fails naming it.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/**
 * Budgets: gzipped KB (1024 bytes, gzip level 9), set on 2026-10-17 (the point clouds and PMTiles on 2026-10-19). Under
 * each, its history: the budget it was raised from, what made the code grow, and by how much.
 */
export const BUDGETS = {
  /** The engine through WebGPU, which maps load where the browser has it (3D Tiles included) */
  // 596  set at the switch from the WebGL2 engine (#146): 567.3 KB measured
  // 605  Gaussian splats in 3D Tiles: their decoding (SPZ) and their pipeline, sorted back to front       +7.9
  // 608 Gaussian splats sorted on the GPU (a counting sort in four compute dispatches)                +2.4
  // 610 splats drawn off the frame's pass, single-sampled, laid over it                               +1.8
  // 611 GPU timing in the engines published (`map.report()`: each layer's GPU time)                   +0.7
  // 616 earcut 0.4.12: its holes bridged through an index of chunks (faster on many holes), more code    +4.6
  // 623 raster masks: the rings clipped to each tile, the stencil pass clearing what they leave out      +7.3
  // 624 the masks' polygons joined: counted one by one, marked kept over their boxes                      +0.8
  // 626 a raster's source changed in place (its stale tiles kept until replaced), 3D Tiles' features hidden  +1.5
  // 628 models along paths: the paths kept, the instances placed at each time                          +2
  // 635 models' animations: their rigs read and posed, the skinned pipelines (made with the first)       +6.8
  // 642 videos thrown onto the scene: the projectors' depths, their pass, the frames copied from the page    +6.3
  // 645 videos on quads in space: their pipeline, the projective coordinates                              +2.1
  // 651 lines of sight: the probe looking along a line, its ends on the surfaces drawn, the lines drawn     +5.3
  // 653 models culled: the instances the camera and the sun can show picked, drawn in place of all         +2.6
  // 657 the relief round a viewshed's observers: its tiles loaded and drawn in their cubes, wherever the view  +4.1
  // 658 the relief round the projectors too, in their depths                                               +0.9
  // 659 the relief along the lines of sight, a source slowing down when its server throttles, video frames through a
  //     canvas where WebGPU takes no video (Firefox)                                                       +0.5
  // 661 custom layers drawn by the page's own WebGL: its canvas copied, its depth tested against the scene's   +1.4
  // 663.5 vector tiles out of view kept on the GPU, shown again without an upload (a zoom out and in again)   +2.5
  // 673   EPT point clouds: its ept.json and hierarchy files read, its nodes' files asked of the workers +9
  // 677.5 Potree 2.0: its metadata and hierarchy chunks read, its nodes asked of the workers +4
  // 678.5 the relief past the edge of its coverage: the ground served goes on, a tile not served its ancestor's +0.5
  // 681.5 the world again on each side when the flat view is wider: the copies it reaches, the tiles seen on them
  //       selected, the ground and the layers drawn again a world over, the labels placed on a copy that shows them +3
  // 685.5 Potree 1.x: its cloud.js and hierarchy files read, its nodes' files asked of the workers          +4
  // 687   custom layers picked: their picking pass where they drew, at their depth (its shader)            +1.5
  // 687.5 an orthographic camera: its projection, the tiles and labels at the scale of the center           +0.2
  // 688.5 the world's copies picked, the squares of a layer seen on a copy kept                                 +0.5
  // 689   the fills' patterns over the relief on the globe: the ground under a pixel found on the sphere (#255) +0.4
  // 694   the polar caps of the rasters whose grid reaches the poles: their images asked of the page, their pipeline
  //       (#252)                                                                                         +4.9
  // 698   a flat view in Lambert-93 and the CC zones: the conic projection, its plane in the view (#316)     +3.7
  // 703.5 effects over the frame: the page's passes in WGSL, the frame drawn into their textures (#182)        +5.4
  // 706.5 the effects read the features' ids: the picking pass over the canvas, the fills' ids pipelines (#182)  +3
  // 708.5 the fills over the relief: each pixel's feature found before the frame (#351)                          +1.7
  // 709.5 refused 3D Tiles and point clouds never asked again, the page's check outside its borrow (#262)    +0.6
  // 712.5 the models' morph targets: their weights in the rig, the vertices blended again (#277)         +2.8
  // 716.5 a flat view in a UTM zone: the transverse Mercator, its series around the center (#252)       +3.7
  // 724   shader layers: the page's geometry and WGSL through the engine's pipelines, solid and picked (#254) +7.3
  // 724.6 the WebGL2 fallback's splats sorted in the decoding workers (the order kept in their tile)                       +0.5
  // 726.8 tiles lifted to the relief's top under them (the old tile selection): summits rising from under the screen   +2.2
  // 726.9 the vector tiles' lines in the ground's perspective (wider near the eye, narrower far)         +0.1
  // 727.5 labels matched across tiles of other levels (their boxes, their anchors near): no blinking         +0.5
  // 728.4 a view drawn into another target than the canvas (`render_view`: an immersive session's eyes)          +0.7
  // 730   a coverage volume (#264): the camera's rays marched through the observers' reach, a haze over the frame +1.6
  // 734.8 volumes between a floor and a ceiling (#265): prisms over the ground or the sea, their table, shaders  +4.8
  // 736.7 a GeoJSON fill's prisms held to the ground under each square of its grid (#251): its walls 20 % cheaper +1.9
  // 736.9 polar stereographic views (#252): the polar conic, a projected plane's tiles drawn as a grid       +0.2
  // 738.2 labels matched in a grid of their anchors, a hasher of small keys: setSymbols 3.7 s to 0.8 s a drag   +1.3
  // 738.6 a label shown held against one it only just overlaps (the streets' names no longer blink)       +0.4
  // 739   a block of a network's grid inside the frustum whole taken at once: a polar view's grid lines 10× cheaper +0.4
  // 740.1 tiles held split near their size (`tiles::Previous`), weighed against the view's real axis             +1.1
  // 740.2 a point cloud's vertical offset (`verticalOffset`): a scan not georeferenced set on the ground         +0.1
  // 740.4 the eye kept above the relief (`collisions`, #414)                                                     +0.2
  // 742.2 the eye held before the buildings (`collisions: { buildings }`, its arm and what stands round it)     +1.7
  // 742.7 a line's piece in relief in as many parts as the relief bends along it (`strip_point`)                 +0.5
  // 744.7 3D Tiles measured by their oriented boxes (`Bounds`), a download kept a while out of view              +2.0
  // 745   a 3D Tiles mesh's indices in 16 bits where its vertices fit (`short_indices`)                          +0.3
  // 745.3 an ADD tile's children left out where it meets the error; a download in its grace takes no turn        +0.3
  // 745.7 3D Tiles' levels flown through skipped in a flight (`Refinement::flight`)                              +0.4
  // 746.6 the buildings drawn nearest first (`nearest_first_into`)                                               +0.9
  // 748.1 a 3D Tiles mesh's vertices quantized, 12 bytes in place of 20 (`Quantization`, #426)                   +1.5
  // 748.2 a 3D Tiles layer's textures compressed or not (`setTiles3dCompressTextures`, #427)                   +0.1
  // 750.7 3D Tiles changes of level faded, dithered (`tiles3d::fade`, #428)                                       +2.5
  // 753.0 fills over the relief: each pixel's feature by its ground point in its square's triangles (#351)        +2.3
  // 762.0 a vector style's data-driven fills over the relief: each pixel's color by its ground point (#351)       +9.0
  // 763.6 the 3D Tiles' tiles kept on the CPU as decoded, uploaded again from there (#448)                        +1.6
  // 768.6 immersive sessions through WebGPU: the eyes, rays and picking of `engine::xr` (#185)                    +5.0
  // 772.2 labels placed over several frames while the camera moves (`Stepping`)                                   +3.6
  // 775.8 vector lines over the relief sorted by their parts (`vectors::sort`, #424)                              +3.6
  // 778.4 GeoJSON lines over the relief sorted by their parts too (`features::parts`, #424)                       +2.6
  // 778.5 the engine's `webgpu` feature (the fallback built without it): the same code, laid out otherwise          +0.1
  // 778.8 a coarse tile of the globe tested with the sphere's bulge between its samples (`tiles::bulge`)          +0.3
  // 779.8 a server's blank tiles counted as no tile: their length, then the FNV-1a of their bytes (`blankTiles`)   +1.0
  // 780.1 the host behind ports (`host`: the requests, the decoded images, the target), built natively (#500)     +0.3
  // 780.8 the extrusions' draw list encoded by the backend (`render::draw`: its store, its materials, #501)        +0.7
  // 781.8 the projections of crates/domain/geodesy, the SDK's too (#499): any ellipsoid, Krüger to the sixth order summed
  //       by Clenshaw's recurrence, the latitude back by Newton's steps                                          +1.0
  // 782.2 the page's effects listed by the scene and described in the core (#529, step 5: Metal draws them too)    +0.4
  // 782.3 the renderers in crates/renderers/ (#529): the panics' source paths a few bytes longer                  +0.1
  // 783.1 the frame walked from its graph's order (`graph::ORDER`, #529, step 6): a node at a time            +0.8
  // 783.2 a raster source's tiles in the scene (`isard_scene::raster::RasterTiles`, #529, step 7)              +0.1
  // 783.5 the circle layers in the scene (`isard_scene::data::circles`, `Material::Circles`, #529, step 8)        +0.3
  // 785.4 the line layers in the scene (`isard_scene::data::lines`, `Material::Lines`, #529, step 8)            +1.9
  // 785.7 the network and the flows in the scene (`isard_scene::networks`, `isard_scene::weather`, #529, step 8)  +0.3
  // 782.1 lowered: a draw's groups made by one function, not a copy per layer type (`render::draw::groups_of`)  -3.7
  // 783.4 the splats sorted and projected from the scene's dispatches (`isard_graphic_engine::renderer::compute`,
  //       `isard_scene::city::splats`: their order, their rules every backend's; #529, step 8: Metal sorts them too) +1.3
  // 783.8 the point clouds shared with the native build: a point picked and a cloud's description as Rust values  +0.4
  // 785.0 the point clouds' points and EDL in the scene (`isard_scene::lidar::points`, `Material::Points`, `Material::Edl`,
  //       `Pass::Offscreen`, #529, step 8)                                                                  +1.2
  // 785.6 the clipping volume in the core (`isard_core::analysis::clip`), every backend's; `Material::clipped`     +0.6
  // 786.1 the point clouds' review: their look, node and loading one implementation each (`Look::of`, `Draw::of`,
  //       `NodeLoad`), a whole small file's part shared; the 3D Tiles cut by the clipping volume again        +0.5
  // 789.3 a point cloud's CRS read by the engine from its file (`isard_geodesy::file_crs`: the WKT, a proj4 definition, an
  //       EPSG name), the browser's and the native engine's; read on bytes, no float parser nor string searcher +3.2
  // 789.9 a point cloud's default classes and ramp in the engine (`isard_lidar::style`), drawn before the page's
  //       style and natively                                                                                +0.6
  // 803.2 a cloud cut in files following the camera in the engine (`isard_lidar::files`, `copc/follow.rs`: the files
  //       over the view asked as it stops, the nearest kept, a VPC read; the browser's and the native engine's) +13.3
  // 803.7 the blocks' triangles turned out by their faces' normals (`city::extrusion::outward`)         +0.5
  // 808.7 the frame drawn from the scene's graph (`isard_scene::graph::walk`, its targets), the backend's parts in
  //       the scene's place: the graph's code in the engine, where wgpu walked the nodes by hand            +5.0
  // 809.1 the engine's crate (isard-engine: its host, a layer's state without a GPU), the trait cut in two      +0.4
  // 809.9 the layers' own lists in the frame graph, the off-frame node drawn from the walk                  +0.8
  // 810.7 the camera's moves, relief following and collisions in isard-engine, asking the backend through two traits
  //       (`navigation::Ground`, `navigation::Probes`; #538 step 5)                                         +0.8
  // 810.8 each list of the frame graph laid as its layer says (`graph::Layering`: its copies of the world, the labels
  //       above the shadows, its columns of the swipe), the walk's, every backend's                         +0.1
  // 811.2 the scene's layers held through isard-engine's SceneLayer, the wgpu wrappers' state forwarded to them
  //       (`delegate_state!`: a function of each wrapper's for every method of `LayerState`)                +0.4
  // 811.6 the vector tiles' state and preparation the scene's, held through SceneLayer                        +0.4
  // 812.3 the raster sources' loading in isard-engine (`isard_engine::raster`: requests, queue, throttling, preload,
  //       the pool's uploads through `Uploads`), the polar caps the backend's: code across crates inlined otherwise +0.7
  // 813.3 the map's ground and the frame's preparation in isard-engine (`Map::prepare_slots`, `FrameHooks`): the
  //       sequence generic, the backend's part through its hooks, the map set aside while they run               +1.0
  // 813.7 the map's API in isard-engine (vector tiles, styles, labels and atlases, reached as the scene's layers through
  //       `LayerState::scene_mut`), wgpu's JavaScript API calling it as the native app on Metal does         +0.4
  // 815.6 materials described at run time in the core (`isard_graphic_engine::renderer::custom`: interned, counted, their pipelines
  //       let go once unused), any backend's; the page's shader layers move onto them next, their own pipelines gone +1.9
  // 823.5 the page's shader layers the scene's custom layer (`isard_scene::custom`: its attributes and textures given
  //       one by one, its material interned again), its uniforms and textures declared by the core, its group laid out
  //       per material; wgpu's own pipelines for them gone, the same layer drawn natively by wgpu and Metal        +7.9
  // 824.8 the probes in isard-engine (`isard_engine::probe`: asked, answered, the relief through `Ground`), wgpu
  //       drawing them alone, as any backend                                                                    +1.3
  // 826.7 the 3D Tiles layer's loading in isard-engine (`isard_engine::tiles3d`: fetched, selected, uploaded through
  //       its backend, `TileBackend`), wgpu's part its uploads of the browser's bitmaps and the fallback's sorts  +1.9
  // 827.2 a WebGPU exception caught where the 3D Tiles' pipelines are made (`gpu::catching`), the Engine left usable;
  //       an empty group in place of the splats' missing one (Firefox)                                       +0.5
  // 827.6 the backdrop's materials in a layout each, of their uniforms' size (Firefox drew no globe without)      +0.4
  // 826.4 lowered: the WebGL2 fallback removed, its splats' plumbing (`TileExtra`, the workers' sorts) and the
  //       `webgl` cfgs gone                                                                                   -1.2
  // 827.6 the lines on the relief cut where they pass behind the eye, not left out (a street under a camera close to
  //       the ground drawn), their width against the center at its altitude: the lines' shaders               +1.2
  // 828.8 a text along a line shown once within half its `symbol-spacing` of the same text shown, in the placement
  //       (`ShownTexts`: the screen anchors by text number), MapLibre's `anchorIsTooClose` on the labels shown  +1.2
  // 872.9 a vector tile's features' styles read per primitive (`isard-data::style`) and packed into their texels by
  //       the renderer (`isard-graphic-engine::renderer`, `setVectorTileStyles`): 831.3 KB measured          +44.1
  // 894   one renderer walk for every backend (`isard-rhi`'s encode), the groups' layouts made from what
  //       the modules declare, read when the code is written (`shaders/reflected.rs`, no naga shipped), the
  //       hand-written layouts and wgpu's own walk deleted: 851.2 KB measured                              +19.9
  // 973   a vector layer's style layers read by the engine into zoom curves (`maplibre_style::rule`: the style's
  //       expressions compiled and evaluated in the engine), with its style loaded there (`loadVectorStyle`):
  //       934.8 KB measured after #654                                                                    +79
  // 1056 the relief's loading in the engine (`isard_layers::relief`: the presets, grids, encodings, DTED and the
  //       composed sources resolved and read there), the TypeScript's loaders gone: 1006.1 KB measured       +83
  // 1133 the city in the engine (slice 18: the placed trees, lamps and furniture chosen there, the volumes' shapes
  //       and the roofs' kinds made there) with main's weather and point clouds: 1079.2 KB measured          +77
  // 1191 a basemap's labels streamed with its tiles and joined by the engine (slice 16.4d: the labels' tiles at one
  //       level per source tile, the tasks of labels alone): 1133.9 KB measured                              +58
  // 1254 the rasters of another grid planned by the engine on the web (slice 13.2 and 13.3: the reprojection's plans,
  //       the source images' cache and the polar caps there), with main's sprite sheets and videos' KLV read by the
  //       engine: 1194.4 KB measured                                                                        +63
  // 1300 a vector style's and the fill and line layers' fills and lines over the relief drawn into the ground's
  //       composed pages (slice 15.3: the pages' views, lists and anchors; the prisms, the pixels' colors and
  //       features, the lines' sorting by parts they replace removed), with main's military symbols: 1238.4 KB
  //       measured                                                                                          +46
  'isard_webgpu_bg.wasm': 1300,
  // isard_webgl2_bg.wasm's budget gone with the WebGL2 fallback: on the web, isard is WebGPU only (decided
  // 26/11/2026); the browsers without WebGPU get a clear error, no second engine
  /** The point cloud module (the LAZ decoder of COPC), loaded by the decoding workers with the first point cloud */
  // 58.5  EPT's nodes: whole LAS and LAZ files of LAS 1.0 to 1.4, point formats 0 to 3 (their LAZ codecs)    +12
  // 60    Potree 2.0's DEFAULT nodes decoded                                                              +1.3
  // 64.6  laz 0.14: a COPC chunk decoded 1.4 to 3 times as fast (native, 61.5 KB measured)               +4.6
  // 68.3 the files of LiDAR HD's tiles read from their vector tiles (`readLidarHdTile`): the engine carries no vector
  //      tile decoder                                                                                         +3.7
  // 72   that vector tile read by isard's one MVT reader (`isard-layers`): its columns, its errors named (68.6 KB
  //      measured)                                                                                            +0.4
  // 88   the point clouds' tasks run here (`runPointCloudTask`, slice 21.4): the Fetch port's downloads (wasm-bindgen's
  //      promises, the abort, the page's request rules), a COPC file's head read for its VLRs (84.0 KB measured)  +16
  'isard_points_bg.wasm': 88,
  /** The Potree module (the point cloud module with Brotli and its dictionary: Potree 2.0's BROTLI nodes), loaded by the
   * decoding workers with the first BROTLI node only */
  // 141  set with Potree 2.0's BROTLI nodes: the point cloud module and Brotli (its dictionary 120 KB raw)
  // 146.1 brotli-decompressor 6: Potree 2.0's BROTLI nodes decoded twice as fast (the iTowns lion, wasm: 277 ms, not 575) +5.1
  // 155.3 laz 0.14, the point cloud module's (147.9 KB measured)                                          +9.2
  // 163.9 the system crate's web ports, `createImageBitmap` (156.1 KB measured, budget +5 %)              +8.6
  // 185.2 the point clouds' tasks, as the point cloud module (slice 21.4; 176.4 KB measured)                  +21.3
  'isard_potree_bg.wasm': 185.2,
  /** The 3D Tiles module (a tile's content decoded for the GPU: b3dm, i3dm, cmpt, glb, pnts, meshopt), loaded by the decoding
   * workers with the first tile */
  // 72.5 Gaussian splats (KHR_gaussian_splatting, its SPZ streams): their covariances for the GPU            +5.9
  // 80   models' animations: their nodes kept as a tree, their skins, clips and rig for the engine           +7.2
  // 90   i3dm (a model repeated at its instances) and cmpt (its tiles merged): decode no longer inlined (a cmpt
  //      decodes its tiles through it)                                                                    +9.7
  // 90.5 the point formats 0 to 3 of the shared point code                                              +0.2
  // 92.5  the morph targets read, their weights' channels and sets in the rig (#277)                    +1.7
  // 93.7 the WebGL2 fallback's splats sorted in the decoding workers (`SplatCenters`)                                    +1.2
  // 93.8 a 3D Tiles mesh's indices in 16 bits where its vertices fit (`short_indices`)                                   +0.1
  // 94.6 a 3D Tiles mesh's vertices quantized in the workers (`Quantization`, #426)                                    +0.8
  // 99.5 a 3D Tiles tile's opaque images compressed in the workers, BC1 or ETC1 (`texture`, #427)                      +4.9
  // 98.5 lowered: the WebGL2 fallback's splats no longer sorted in the workers (`SplatCenters` gone, 98.0 KB
  //      measured)                                                                                        -1.0
  // 107  its glTF, meshopt, Draco and KTX2 reading moved to isard-graphic-engine::formats (102.0 KB measured)      +8.5
  // 151  bindings/tiles3d: the content's task run here (slice 20.5): its download through the Fetch port (web-sys),
  //      the SPZ streams inflated by flate2, the words written, a model's glTF read (143.8 KB measured)          +44
  'isard_tiles3d_bg.wasm': 151,
  /** The SOG module (the 3D Tiles module with SOG splats' lossless WebP decoded: `addSplats`), loaded by the decoding
   * workers with the first SOG file only */
  // 136 set with SOG files (`addSplats`): the 3D Tiles module, image-webp (60 KB of it), the pieces cut
  // 144  the 3D Tiles module's models' animations                                                        +7.3
  // 154.5 the 3D Tiles module's i3dm and cmpt                                                              +10.1
  // 155  the point formats 0 to 3 of the shared point code                                              +0.3
  // 157   the morph targets read, their weights' channels and sets in the rig (#277)                    +1.8
  // 158.3 the 3D Tiles module's: the WebGL2 fallback's splats sorted in the decoding workers (`SplatCenters`)           +1.3
  // 158.4 a 3D Tiles mesh's indices in 16 bits where its vertices fit (`short_indices`)                                 +0.1
  // 159.2 the 3D Tiles module's vertices quantized (`Quantization`, #426)                                              +0.8
  // 163.8 the 3D Tiles module's opaque images compressed (`texture`, #427)                                            +4.6
  // 162.9 lowered: the 3D Tiles module's `SplatCenters` gone with the WebGL2 fallback (162.4 KB measured)        -0.9
  // 175.8 the 3D Tiles module's glTF reading moved to isard-graphic-engine::formats (167.4 KB measured)       +12.9
  // 224.3 bindings/sog: the 3D Tiles module's task with SOG read, as above (213.6 KB measured)                   +48.5
  'isard_sog_bg.wasm': 224.3,
  /** The Draco module (bindings/draco: Draco geometry decoded by draco-core, the decoder alone), loaded by the decoding
   * workers with the first file the 3D Tiles module hands over with Draco requests, in place of Google's decoder
   * (gstatic.com) */
  // 199.1 set with the module: 189.6 KB measured, the 3D Tiles module's 99.4 and draco-core's
  // 109.5 the decoder alone (bindings/draco), the 3D Tiles module reading the tile with its geometry (104.3 KB
  //       measured)                                                                                      -89.6
  // 267  the 3D Tiles module built with draco-core (slice 27.2c: Draco decoded in the format's worker, the task one
  //      call; 254.3 KB measured)                                                                       +157.5
  // 112.5 the decoder alone again, the 3D Tiles module running the task again with its geometry (slice 27.2c: the
  //       Draco page's first image 0.26 s later on Fast 4G with the 3D Tiles module carried twice; 107.1 KB
  //       measured)                                                                                     -154.5
  'isard_draco_bg.wasm': 112.5,
  /** The KTX2 module (bindings/ktx2: the 3D Tiles module with KTX2 images transcoded by basisu),
   * loaded by the decoding workers with the first file the 3D Tiles module hands over for its KTX2 images, in place of
   * three.js's Basis transcoder (jsDelivr) */
  // 633.9 set with the module: 603.7 KB measured, the 3D Tiles module's 99.4 and basisu's, all its sources and targets
  //       (three.js's C++ transcoder was about 220 KB, but its embind needed `'unsafe-eval'` and a CDN)
  // 420.0 basisu trimmed to glTF's sources (ETC1S, UASTC LDR: `KHR_texture_basisu`) and the targets read: its HDR and
  //       XUASTC sources, its PVRTC, ATC and FXT1 targets behind features left off (vendor/basisu)       -213.9
  // 327  the transcoder alone (bindings/ktx2, `isard_ktx2_bg.wasm`), without the 3D Tiles module (315.1 KB
  //      measured)                                                                                       -93.0
  // 587.6 the 3D Tiles module built with basisu and draco-core (slice 27.2c, as the Draco module; 559.6 KB
  //       measured)                                                                                     +260.6
  // 484  without draco-core, Draco geometry decoded by the Draco module (460.9 KB measured)              -103.6
  'isard_ktx2_bg.wasm': 484,
  /** The COLLADA module (bindings/collada: COLLADA models read by quick-xml and isard-graphic-engine), loaded by the
   * decoding workers with the first COLLADA model */
  // 70.5 set with the module: 67.1 KB measured, most of it the COLLADA reader (formats::collada), then quick-xml's
  //      parser (no default feature: no encodings, no serde), f64 parsing and the hash maps (twiggy)
  // 90.7 slice 27.2d: the whole task in the module, as natively (its textures through the Fetch port with the page's
  //      request rules, side by side; its images decoded by createImageBitmap): 86.4 KB measured, the task's future
  //      the largest function (twiggy)                                                                          +20.2
  'isard_collada_bg.wasm': 90.7,
  /** The IFC module (bindings/ifc: an IFC file's STEP text read by isard-layers' city::ifc, its parts put together),
   * loaded by the decoding workers with the first IFC model; web-ifc, which meshes it, is fetched beside it */
  // 105.6 set with the module: 100.6 KB measured (the STEP reader, the product classes' table, isard-geodesy's
  //       projections for the map conversion, serde_json for the summary); beside web-ifc's 1.6 MB
  'isard_ifc_bg.wasm': 105.6,
  /** The vector tiles module (bindings/vector-tiles: the vector tiles read, those of `vectors()` styled, cut to the tile
   * and made ready for the GPU), loaded by the basemap workers with the first tile */
  // 36  buildings extruded there too (earcut's roofs, the walls)                                  +2.5
  // 37  bends of the lines' pieces (for their joins and offset)                                   +0.6
  // 38  buildings' roofs                                                                          +5.7
  // 44  roofs over concave outlines                                                               +2.7
  // 51.5 earcut 0.4.12: its holes bridged through an index of chunks (faster on many holes), more code   +4.3
  // 59.1 the vector tiles read there by isard's one MVT reader (`isard-layers`), into columns copied out to the
  //      workers (56.3 KB measured)                                                                          +5.4
  // 153.8 the MapLibre style evaluated there (`isard-layers::maplibre_style`: its JSON read by a reader of its own,
  //       its expressions, legacy functions and filters compiled, colors, numbers written as JavaScript writes them,
  //       the standard library's case tables) and the styles of the tiles' features (`vector_tiles::styles`): 146.5 KB
  //       measured. The growth accepted by Kevin on 2026-11-30, for a tile's styles 2 to 5 times faster      +94.7
  // 169.5 a tile prepared there in one call (`isard-layers::vector_tiles::prepare`): 161.4 KB measured. The growth
  //       accepted by Kevin on 2026-11-30: the cut and tessellation moved from the worker's TypeScript into the module
  //       (worker -1.8 KB), the vectors job up to 2.5 times faster                                          +15.7
  // 180.3 the vector tiles downloaded there, through the `Fetch` port (`isard-system::web`: the worker's `fetch`, its
  //       timeouts, the page's request rules; wasm-bindgen's futures), the worker's TypeScript download gone:
  //       171.8 KB measured                                                                                  +10.8
  // 252.7 the tile archives read there (`isard-layers::xyz::archive`: PMTiles, MBTiles on `graphic-engine`'s SQLite
  //       reader, gzip through `flate2`), the page's and the worker's TypeScript readers gone: 240.7 KB measured
  //       (bytes accepted, Kevin 2026-12-05; its compile time measured in the slice's report)               +72.4
  // 180.3 the tile archives moved to a module of their own (`isard_archives_bg.wasm`), loaded with the first file: a
  //       vector map never loads their reader, its downloads HTTP alone: 172.0 KB measured                  -72.4
  // 202.0 the trees, street lamps and furniture placed there (`isard-layers::city::placed`: `placeTrees`,
  //       `placeLamps`, `placeFurniture`), the worker's TypeScript jobs gone (worker -2.1 KB): 192.4 KB measured
  //       (bytes accepted, Kevin 2026-12-05)                                                                 +21.7
  // 260.0 a basemap's labels made there (`isard-layers::labels`: candidates, glyph ranges read, texts shaped, icons
  //       laid out), the worker's TypeScript labels job gone: 247.4 KB measured with the placed things (bytes
  //       accepted, coordinator 2026-12-15; compile in node, median of 21 fresh processes, measured before the
  //       placed things: lazy 0.70 → 0.96 ms, eager 4.1 → 5.2 ms)                                         +58.0
  // 276.4 its tasks download their source tile themselves and keep it (slice 27.2b: the worker's cache of source
  //       tiles, the placed things' task in one call; 263.2 KB measured)                                  +16.4
  'isard_vector_tiles_bg.wasm': 276.4,
  /** The archives module (bindings/archives: the tiles of PMTiles archives, MBTiles files and GeoPackages read in
   * place by `isard-layers::xyz::archive`, a COG's head and tiles by `xyz::cog`), loaded by the page or a basemap
   * worker with the first of them */
  // 97.3 set with the module: 92.6 KB measured (the PMTiles directories, `graphic-engine`'s SQLite reader, gzip
  //      through `flate2`, the `Fetch` port's range requests, wasm-bindgen's futures and the allocator, twiggy)
  // 140.4 what a file is added as and the basic style made in Rust (`archiveLayer`, `basicStyle`, slice 12.5): their
  //       metadata read and the style written by `serde_json`, 133.7 KB measured (bytes accepted)          +43.1
  // 192.0 COGs and GeoPackage tile tables read there (slice 13.4: `graphic-engine`'s TIFF reader with LZW through
  //       `weezl`, `xyz::cog`'s grid, colors and values, `archive::geopackage`), the page's and the workers'
  //       TypeScript readers gone (`tiff.ts`, `cog.ts`, `cogloader.ts`, `geopackage-tiles.ts`): 182.8 KB measured
  //       (bytes accepted)                                                                                 +51.6
  'isard_archives_bg.wasm': 192.0,
  /** The NITF module (bindings/nitf: the images of a NITF file as raster layers and their tiles made from its blocks
   * by `isard-layers::xyz::nitf`), loaded by the page or a basemap worker with the first NITF file */
  // 110.6 set with the module (slice 13.6): 105.3 KB measured (`graphic-engine`'s `formats::nitf` with `zune-jpeg`
  //      for the JPEG blocks, `isard-layers`' `xyz::nitf`, the `Fetch` port, wasm-bindgen's futures and the allocator),
  //      the SDK's TypeScript reader gone from the page and the workers; out of the archives module, so that a
  //      PMTiles or MBTiles file never downloads or compiles the JPEG decoder
  'isard_nitf_bg.wasm': 110.6,
  /** The military symbols module (bindings/military-symbols: a symbol of MIL-STD-2525 or APP-6 drawn as an image
   * from its code by `isard-layers::defense::symbols`), to be loaded with the first symbol a map draws without
   * milsymbol; nothing loads it yet (the port « SIDC → image » of slice 23.4 will) */
  // 575.7 set with the module: 548.3 KB measured (3084 KB raw). Its tables were most of it (milsymbol's frames, icons
  //      and modifiers as JSON, 2.4 MB raw, and Arimo's outlines for the icons' letters), then serde_json that read
  //      them and tiny-skia that fills and strokes; a file of its own so that no other map downloads them, where
  //      milsymbol's own bundle is 862 KB raw
  // 539.5 the tables as bytes read in one pass (`data/defense/symbols.bin`, 2.3 MB raw, 302 KB gzipped, and
  //      `glyphs.bin`, 40 KB gzipped), serde_json gone from the module: 513.8 KB measured (2752 KB raw); done for
  //      the first symbol's time (natively 8.1 ms before, 1.6 ms after), the bytes come with it          -36.2
  // 580.2 a symbol's fields written around its frame (`symbols/amplifiers.rs`): serde_json back in the module to read
  //      them (a JSON object, as the layer's provider is given them), the widths milsymbol counts per character in
  //      the tables: 552.6 KB measured (2837 KB raw)                                                     +40.7
  'isard_military_symbols_bg.wasm': 580.2,
  /** The regrid module (bindings/regrid: a Web Mercator vector tile made from the tiles of a source in another grid by
   * `isard-layers::vector_tiles::regrid`), loaded by a basemap worker with the first such tile */
  // 90.0 set with the module (slice 13.5): 85.7 KB measured (the vector tiles' reader and writer, isard-geodesy's
  //      built-in projections, serde_json for the grid its URL carries, wasm-bindgen's futures), the SDK's TypeScript
  //      (`regrid.ts`, `clip.ts`, `mvt-writer.ts`) gone from the workers; out of the vector tiles module, which every
  //      map's workers compile (49 KB more there when tried), so that only a map with such a source pays for it
  'isard_regrid_bg.wasm': 90.0,
  /** The grid module (GRIB2 and NetCDF files read into grids, `map.readGrids`), loaded by the basemap workers with the
   * first file: most of it the standard library's formatting and parsing of numbers (CF dates, the grids' JSON) */
  // 59  wind of a city's streets (the buildings on a grid, the potential flow round them)         +7
  // 66  GRIB2's CCSDS packing (AROME's, ECMWF's open data)                                        +2.4
  // 68.5 NetCDF's records and GRIB2's packings bounded by their data, NetCDF's longitudes going west    +1.5
  // 74.4 `readGrids` as a task (slice 22.4): the file downloaded by the `Fetch` port, the page's request rules,
  //      wasm-bindgen's futures; the grids handed back as words (70.9 KB measured)                          +3.9
  // 89.9 the street wind's task (slice 22.5): the style loaded, the vector tiles read by `mvt` (85.6 KB measured) +15.5
  'isard_grid_bg.wasm': 89.9,
  /** The coordinate grids module (bindings/coordinate-grids on `isard_layers::coordinate_grids`: the MGRS grid's and a
   * CRS grid's lines and labels, `addMgrsGrid`, `addCrsGrid`), fetched by the page with the first grid */
  // 36.3 set with the coordinate grids moved out of the geodesy module (slice 10): 34.6 KB measured, the built-in
  //      projections included to convert the CRS grids' points itself
  'isard_coordinate_grids_bg.wasm': 36.3,
  /** The services module (bindings/services on crates/domain/services: the requests of geocoding, routes, isochrones,
   * altitudes, WMTS capabilities, OGC API collections and tilesets written, their answers read, the tile matrix sets of
   * WMTS layers and OGC tilesets), fetched by the page with the first service asked, or at idle beside a search box */
  // 110 set at the services' single implementation, its answers read from JSON and XML (serde_json, quick-xml):
  //     107.0 KB measured, the growth accepted by Kevin on 2026-11-30 (main's TypeScript did geocoding and WMTS
  //     capabilities in some 3 KB)
  // 154 the tile matrix sets (isard-layers' xyz::tile_matrix_set) and OGC API tilesets read in Rust, their steps of     +39.1
  //     several requests: 146.7 KB measured; compiled in 0.62 ms instead of 0.41 (Bun, median of 30); the TypeScript
  //     modules 3.8 KB smaller (wmts.ts, tms.ts, the tilesets of ogcapi.ts)
  // 182.8 a vector tileset in another grid named and its map zooms computed there (slice 13.5: `regriddedSource`, with
  //     isard-geodesy's built-in projections and `xyz::reprojection`'s zooms), in place of the reprojection module
  //     embedded in the package (29.3 KB, gone): 174.1 KB measured                                            +28.8
  'isard_services_bg.wasm': 182.8,
  /** The geodesy module (bindings/geodesy on crates/domain/geodesy: the CRSs' projections and their names,
   * `geodesy/geodesy.api.ts` on it), embedded in base64 in a module of the package and compiled at its first CRS, with
   * its bindings */
  // 32  set at the single implementation of the projections (#499): 30.4 KB measured (20 KB of WebAssembly, 27
  //     in base64, its bindings 3)
  // 68  the SDK's CRSs generated from bindings/geodesy (slice 10.2): the proj4 reader (numbers parsed, its errors
  //     written), the registry of names and the application's objects, the class `Crs`                      +34.6
  // 47.5 the proj4 reader moved to the texts module, which hands this one a definition's parameters: 45.2 KB
  //      measured (its WebAssembly 69 KB raw, the registry of names and the class `Crs`; main's 49.6)       -20.5
  // 43.9 the proj4 definitions no longer kept for the basemap workers, which load no geodesy module since slice 13
  //      (`registerCrsDefinitions`, `crsDefinitionNames`, `crsDefinitionParameters`, `crsDefinitionCount` and
  //      `isComputedCrs` gone): 41.8 KB measured                                                             -3.6
  isard_geodesy: 43.9,
  /** The geodesy texts module (bindings/geodesy-texts on crates/domain/geodesy: MGRS written and read, a .prj's CRS,
   * a proj4 definition's parameters), embedded in base64 in a module of the package and compiled at the first MGRS,
   * .prj or proj4 call, with its bindings */
  // 50.4 set when MGRS and the .prj reading moved there from the SDK's TypeScript (slice 10 of the migration): 48.0 KB
  //      measured (its WebAssembly 75 KB raw)
  // 58.6 the proj4 reader moved here from the geodesy module (slice 10.2), its numbers read by the WKT's parser of
  //      decimals: 55.8 KB measured (its WebAssembly 90 KB raw)                                              +8.2
  // 62.0 the coordinates control's text written there (slice 25.3: `isard_widgets::coordinates` on
  //      `isard_geodesy::coordinate_text`, the texts handed back as strings), here rather than in the map module that
  //      every map compiles: 59.0 KB measured (its WebAssembly 95 KB raw)                                   +3.4
  isard_geodesy_texts: 62.0,
  /** The features module (bindings/features on crates/technique/data: a GeoArrow table's geometry column read from its
   * buffers, WKB included), embedded in base64 in a module of the package and compiled with the first table a feature
   * layer is given, with its bindings */
  // 60.6 set with the module (slice 17.1): 57.7 KB measured (its WebAssembly 137 KB raw: the geometry column's readers,
  //      serde_json for its GeoArrow and GeoParquet metadata, wasm-bindgen's copies)
  // 205  the files' readers (GeoJSON, KML, GPX, CSV, TopoJSON, Shapefile and a zip's directory, quick-xml) and their
  //      exports, the page's TypeScript readers gone (slice 17.2): 195.1 KB measured (its WebAssembly 337 KB raw)  +144
  // 220  a WFS followed's tiles kept and gathered (`FollowedTiles`, isard-data's `gather`, slice 17.5): 209.4 KB
  //      measured                                                                                             +15
  isard_features: 220,
  /** The map module (bindings/map on crates/domain/map: the layers' drawing order, the map's clock, its series of
   * steps, the sun's position), embedded in base64 in a module of the package and compiled with the first map, with
   * its bindings */
  // 27.6 set when the map's time moved there from the SDK's TypeScript (slice 8 of the migration): 26.3 KB measured (its
  //      WebAssembly 39 KB raw, in base64 with its bindings)
  // 30.9 raised from 27.6 when the layers' drawing order moved there from the SDK's TypeScript (slice 8b): 29.4 KB
  //      measured, +2.9 KB (the `MapLayers` class and its bindings)
  // 35.5 raised from 30.9 when the map's clock and sun moved behind its object (`MapModel`, slice 8b.2): 33.8 KB
  //      measured, +4.4 KB (js-sys's objects, dates and arrays read and made at the boundary, the sun's setting)
  // 35.9 raised from 35.5 with the layers' order sent once per reorder (slice 8b.3): 34.2 KB measured, +0.4 KB. What
  //      changes between two map descriptions had moved there too (+7.4 KB, read from the page's objects through
  //      js-sys) and went back to the SDK's TypeScript: setSpec was three times slower, ~30 crossings a layer
  // 41.2 raised from 35.9 when the Géoplateforme's raster templates and basemaps moved there from the SDK's TypeScript
  //      (slice 12.5): 39.2 KB measured, +5.0 KB (the templates written and escaped, five functions and their strings)
  // 43.3 raised from 41.2 when a raster's `{time}` moved there from the SDK's TypeScript (`urlAtTime`, slice 12.5): 41.2 KB
  //      measured, the basemaps' seas and former names (#700) and the template at a time
  // 43.3 kept when a drone video's KLV metadata and the panoramas' walk moved into Rust (slice 24.3): in the imagery
  //      module, not here (107.2 KB with them and serde_json), so that the first map compiles no more than before
  // 45.8 the minimap's view and outline there (slice 25.6, `isard_widgets::minimap`): 43.6 KB measured, +0.5 KB (two
  //      functions and their records; the coordinates' text went to the geodesy texts module instead)        +2.5
  // 49.0 the map's quality there (slice 27.7f, `isard_graphic_engine::streaming::quality`: its levels and 'auto'
  //      kept by `MapModel`): 46.7 KB measured, +0.9 KB, budget measured + 5 %
  isard_map: 49.0,
  /** The imagery module (bindings/imagery on crates/domain/layers' imagery: a drone video's KLV metadata read and its
   * cameras, the panoramas' walk), embedded in base64 in a module of the package and compiled at its first call, with
   * its bindings */
  // 91.4 set with the module (slice 24.3): 87.0 KB measured (its WebAssembly 199 KB raw: the KLV reader, serde_json and
  //      the serde readers of the packets and cameras crossing as JSON), out of the map module compiled with the first map
  // 131.3 (slice 24.3, the panoramas' files read in Rust): 125.0 KB measured, isard-geodesy's projections linked for the
  //      orientations' positions and grid north; paid at the first panorama set or drone video only
  // 152.5 (slice 24.3, a placed photo's glTF binary made in Rust): 145.2 KB measured (126.6 before), the photo's surface
  //      and its glTF JSON written through serde_json's Value; paid at the first photo, panorama set or drone video
  // 144  (slice 24.3): 137.0 KB measured, the glTF JSON's varying part a typed struct, its shared part a text (-8.2 KB)
  // 125  (slice 24.3): 118.8 KB measured, the panoramas' positions converted and their grid north taken through the
  //      geodesy module, no projection or proj4 reading of its own (-18.2 KB)
  // 173  (slice 24 step 4): 164.8 KB measured (118.9 before), Panoramax's STAC API read in Rust through the page's
  //      `fetch` (isard-system's web port, its promises, the request rules); paid at the first Panoramax call or
  //      panorama set, drone video, photo; to shrink (the web port's share not yet measured)
  // 125  (slice 24 step 4): 118.9 KB measured, Panoramax moved into a module of its own (below): a panorama set, a drone
  //      video or a photo compiles no more than before
  isard_imagery: 125,
  /** The Panoramax module (bindings/panoramax on crates/domain/layers' imagery::panoramax: its photos and sequences
   * read from its STAC API through the page's `fetch`), embedded in base64 in a module of the package and compiled at
   * the first Panoramax call, with its bindings */
  // 102.2 set with the module (slice 24 step 4): 97.3 KB measured (its WebAssembly 240 KB raw: isard-system's web fetch
  //       and its promises, the request rules, serde_json and the STAC answers' readers), paid at the first Panoramax
  //       read or photo only; `panoramaxStyle()` asks for no module
  isard_panoramax: 102.2,
  /** The defense module (bindings/defense on crates/domain/layers' defense: a military plan's tactical graphics),
   * embedded in base64 in a module of the package and compiled at its first call, with its bindings */
  // 92.8 set with the module (slice 23.3): 88.4 KB measured (its WebAssembly and bindings 213 KB raw: serde_json and
  //      the readers of the graphics crossing as JSON), paid at the first tactical graphic only
  // 102.2 the images a layer of military symbols asked its provider for (slice 23.4: `MilitarySymbolImages`, its
  //      requests and icons crossing as JSON)                                                              +8.9
  isard_defense: 102.2,
  /** The package's modules (every .js under dist, its folders included, but the workers and the bindings in dist/wasm,
   * budgets of their own), all together; each gzipped on its own here, smaller minified in an application's bundle, and many in it
   * only when imported */
  // 61   equirectangular grid (the Moon)                                                          +2
  // 64   OpenFreeMap basemaps, Terrarium relief, credits by source, Géoplateforme helpers         +5.5
  // 71   map split in modules (+2), labels kept per tile, relief and reprojection in workers (+3) +5
  // 79   other CRSs and rasters in any tile grid (+8), WMTS capabilities, KML, GPX, TopoJSON (+8.5)+16.5
  // 97   icons of the symbol layers (sprites, icon atlas, icon layout and fit to the text)        +7
  // 104  point clouds (their handle, the CRS of a WKT, the palette of the classes)                +1.7
  // 111  PMTiles (the archive reader, `addPmtiles`, the plain style of vector archives)           +5.5
  // 118  request headers, swipe, 3D panels, surface queries                                       +1
  // 120  panoramas (their positions, attitudes and calibrations)                                  +1.3
  // 124  IGN presets and helpers, assets' folder, declarative layers (deprecated forms removed)   +3
  // 423.5 counted in dist's folders too (map, basemap, data, layers, react, ui…): 184 modules, not the top level's 14;
  //       403.3 KB measured (#510)                                                                 +295.5
  modules: 423.5,
  /** The engine's JavaScript bindings through WebGPU and the point cloud module's (wasm-bindgen), their doc comments
   * included: wasm-bindgen copies them as JSDoc */
  // 36   set at the switch from the WebGL2 engine (#146): 34.4 KB measured
  // 36.5 WebGPU's compute passes (the projection of the 3D Tiles' splats)                         +0.1
  // 37   the raster masks and sources (`setRasterMask`, `setRasterSource`)                          +0.1
  // 37.5 videos thrown onto the scene (`addProjector`, `setProjector`, `setProjectorImage`)            +0.4
  // 37.7 videos on quads in space (`addQuad`, `setQuad`, `setQuadImage`, `removeQuad`)              +0.1
  // 37.9 lines of sight (`lineOfSight`, `setSightLines`)                                              +0.1
  // 38   custom layers drawn by the page's own WebGL (`addCanvasLayer`)                                 +0.1
  // 38.2 vector tiles kept out of view (`removeVectorTile`'s `keep`, `restoreVectorTile`)              +0.2
  // 38.4 a cloud's format in its info (`format` optional)                                        +0.1
  // 38.5 an orthographic camera (`setOrthographic`)                                                +0.1
  // 38.7 the rasters' polar caps (`addRaster` and `setRasterSource` take their loader)                +0.1
  // 38.8 a flat view in a conic projection (`setConic`)                                            +0.1
  // 39.1 effects over the frame (`addEffect`, `setEffectValues`, `setEffectEnabled`, `removeEffect`)      +0.2
  // 39.3 the page's check of the engine's requests (`setUrlCheck`, #262)                              +0.1
  // 40.1 shader layers (`addShaderLayer`, `setShaderAttribute`, `setShaderIndices`, `setShaderUniform`…, #254)   +0.8
  // 40.3 the vector tiles in view held to those before (`vectorTilesInView`'s `previous`)              +0.1
  // 40.4 `setCollisions` in place of `setGroundCollision`                                              +0.1
  // 40.5 a 3D Tiles mesh's indices in 16 bits where its vertices fit (`short_indices`)                 +0.1
  // 40.6 `setTilesCacheBudget`                                                                         +0.1
  // 41.3 `renderXrTexture`, `requestPickXr` (#185)                                                     +0.7
  // 41.4 `addRaster`'s blank tiles                                                                    +0.1
  // 42.0 a cloud cut in files: followPointCloudFiles, pointCloudFiles, the workers' loadLidarHdTile        +0.6
  // 42.2 `addTiles3d` throwing the browser's exception, its closure called through `Function.call`        +0.2
  // 44.4 `setVectorTileStyles` (42.3 KB measured)                                                      +2.2
  // 46.7 `addModels`' format (`'glb' | 'collada'`) passed to the engine (44.5 KB measured)                  +2.3
  // 49.1 the point cloud module's glue built from bindings/points, its exports' errors documented (46.8 KB
  //      measured, budget +5 %)                                                                           +2.4
  // 52.2 the point clouds' tasks: `setPointCloudTasks`, `pointCloudArrived`, `pointCloudFailed`, the point cloud
  //      module's `runPointCloudTask` and request rules in place of its decoders (49.7 KB measured)          +3.1
  // 54.9 the imagery's panoramas, videos and projected images in the engine (slice 24), with main's city: their
  //      exports' glue (52.3 KB measured)                                                                     +2.7
  bindings: 54.9,
  /** The other modules' bindings in dist/wasm (wasm-bindgen): the grid module's, and those the workers bundle a copy of
   * (3D Tiles, SOG, Potree, vector tiles, Draco, KTX2) */
  // 56   set when the package's modules were all counted (#510): 53.3 KB measured, 35.9 of it the fallback's
  // 64   the Draco and KTX2 modules' bindings (isard's own decoders in place of Google's and three.js's)    +8.0
  // 24.5 lowered: the WebGL2 fallback's bindings gone with it (23.3 KB measured)                          -39.5
  // 26   the vector tiles module's: the MVT reader's columns, its instance made again after a trap (24.5 KB
  //      measured)                                                                                            +0.2
  // 27.3 the vector tiles module's styles (`VectorStyle`, `styleVectorTile`, `StyledVectorTile`: 26.0 KB
  //      measured)                                                                                            +1.6
  // 29.8 the vector tiles module's downloads (`downloadVectorTile`: wasm-bindgen's promises, its
  //      abort and timers; 28.4 KB measured)                                                                  +2.5
  // 33.9 the coordinate grids module's (`GridDrawing`, `ProjectedGrid`: 32.3 KB measured with the vector tiles
  //      module's downloads)                                                                                  +4.1
  // 37.5 the services module's (`isard_services.js`: its requests written, its answers read; 36.7 KB measured)    +3.6
  // 39.5 the COLLADA module's (`isard_collada.js`: `colladaImages`, `decodeCollada`; 37.6 KB measured)        +2.0
  // 45   the archives module's (`isard_archives.js`: `readArchiveTile`, `describeArchive`, its promises and its
  //      instance made again after a trap; 42.9 KB measured)                                                 +5.5
  // 51.8 the 3D Tiles and SOG modules' glue (bindings/tiles3d: the task's exports, the Fetch port's) (49.3 KB
  //      measured)                                                                                         +6.8
  // 53.6 `geoplateformeWfs` and `ogcFeatures` in the services module (their pages asked and gathered, slice 17.5;
  //      51.0 KB measured)                                                                                   +1.8
  // 56.7 the Potree module's glue: the point clouds' tasks (slice 21.4; 54.0 KB measured)                       +3.1
  // 59.9 the grid module's glue: the grids' task, its download's futures (slice 22.4; 57.0 KB measured)         +3.2
  // 65.9 the NITF module's glue (`isard_nitf.js`: `nitfLayers`, `readNitfTile`, its promises and its instance made
  //      again after a trap, slice 13.6; 62.8 KB measured)                                                    +6.0
  // 71.7 the regrid module's glue (`isard_regrid.js`: `regriddedTile`, its promise, its instance made again after a
  //      trap) and the services module's `regriddedSource` (slice 13.5; 68.3 KB measured)                    +5.8
  // 80.3 the Draco and KTX2 modules' glue now the 3D Tiles module's (`runTiles3dTask`, `runModelTask`, their
  //      promises; slice 27.2c, 76.5 KB measured)                                                            +8.6
  'other bindings': 80.3,
  /** The decoding worker (3D Tiles, glTF, COPC), with the bindings of the modules it runs */
  // 13  COPC chunks (their range requests, the point cloud module's bindings)                     +1.4
  // 15  bindings of the vector tiles drawn as geometry                                            +0.2
  // 16  extrusion layers' roofs                                                                   +0.1
  // 5.5 the 3D Tiles module's bindings in place of the engine's                                  -11
  // 6   the SOG module's bindings beside the 3D Tiles module's (`addSplats`)                         +0.5
  // 6.5 its requests timed while a report records (`map.report()`)                                   +0.2
  // 7   EPT's and Potree's nodes asked, the Potree module's bindings beside the point cloud module's       +0.4
  // 7.5 its requests checked against the allowed origins, the refused reported to the page (#262)     +0.2
  // 7.9 the WebGL2 fallback's splats sorted in the decoding workers (`sortSplats`, `forgetSplats`)                       +0.4
  // 8   a 3D Tiles layer's tiles decoded quantized (`quantized`, #426)                                    +0.1
  // 8.2 a tile's opaque images compressed for the GPU (`compressImage`, #427)                           +0.2
  // 8.7 the Draco and KTX2 modules loaded (their bindings), Emscripten's loaders gone                     +0.5
  // 8.2 lowered: the WebGL2 fallback's splats no longer sorted here (`sortSplats`, `forgetSplats` gone)   -0.5
  // 8.7 the orthophotos' raster tiles decoded here with their four edges read (`decodeImage`, `raster::blank`)  +0.1
  // 9.6 the COLLADA module loaded (its bindings) for the models' COLLADA files; the page's TypeScript reader gone
  //     from the package's modules (-4.5 KB there; 9.1 KB measured)                                    +0.9
  // 11.2 the IFC job: web-ifc's meshes streamed and put together for the IFC module, the module loaded (10.7 KB
  //       measured)                                                                                         +1.6
  // 14.7 a feature layer's file read here (`data/files.ts`, the features module's bindings, the zip's parts inflated by
  //       `DecompressionStream`; 14.0 KB measured)                                                          +3.5
  // 16.2 the 3D Tiles task job, a model's glTF job, the images prepared apart, the module given the request
  //      rules (15.4 KB measured)                                                                            +1.5
  // 17.8 the grids' task job, the grid module loaded and given the request rules (slice 22.4; 16.9 KB
  //      measured)                                                                                         +1.6
  // 19   the Draco and KTX2 modules' glue now the 3D Tiles module's, its TypeScript image preparation and Draco
  //      calls gone (slice 27.2c; 18.1 KB measured)                                                         +1.2
  // 26.3 the vector layers' tiles, the placed things, the COG and NITF tiles run here too: the glue of the vector
  //      tiles, archives, NITF and regrid modules (slice 27.2b; 25.0 KB measured; `basemap.worker.js` lost them)  +7.3
  'decoder.worker.js': 26.3,
  /** The basemap worker (vector tiles cut and styled, drawn into mask images; labels, trees, relief) */
  // 8.6   raster layers of a style, flat extrusions, line gaps, zoom expressions of text sizes
  // 9.2   PNG relief decoded, equirectangular rasters reprojected                                 +1.3
  // 11    icons of the labels                                                                     +0.7
  // 11.8  PMTiles archives (`pmtiles://` sources)                                                 +1.6
  // 13.5  polygons of vector tiles for extrusions                                                 +0.4
  // 14    fills and lines of the vector tiles cut for the engine                                  +1.2
  // 15.5  bindings of the vector tiles module                                                     +1.1
  // 17    trees scattered over the woods                                                          +0.6
  // 18    their cells bounded per tile                                                            +0.1
  // 18.5  grid module's bindings, the grids read there                                            +0.8
  // 19.5  streets' buildings laid on their grid (`streetWind`)                                    +0.4
  // 20    texts along lines every `symbol-spacing`                                                +0.3
  // 21    buildings' roofs (`roof:shape` read)                                                    +0.1
  // 21.5  labels on the roofs of the buildings they stand in                                      +0.5
  // 22    landmarks: the buildings holding a theatre, a museum, a church…                        +0.1
  // 22.5  street lamps placed along the streets                                                  +0.3
  // 23    street furniture from the points of interest, benches along the paths                  +0.7
  // 24    helpers shared (tile URLs, roofs read, things beside a line): less compressible        +0.1
  // 25    decoded tiles' coordinates in one buffer a layer, their cache weighed in bytes          +0.3
  // 25.5  their features' properties as indices into a layer's keys and values                   +0.2
  // 27    Cloud-Optimized GeoTIFFs' tiles decoded (LZW, predictors), their values for the relief    +1.5
  // 27.5  its requests timed while a report records (`map.report()`)                               +0.2
  // 28    its requests checked against the allowed origins, the refused reported to the page (#262)    +0.2
  // 31.2  MBTiles files' vector tiles read in place: the SQLite reader (pages, B-trees, records) in the worker +3.2
  // 33.2  NITF images drawn in the worker: blocks uncompressed, JPEG and CADRG's VQ, tiles of their grids made there  +2
  // 37.2  vector tiles in another grid redrawn as Web Mercator ones: the built-in CRSs (LCC, TM, polar) and the cut   +4
  // 39.4  the vector tiles read by the module's MVT reader: the TypeScript reader gone, the columns shown to the jobs,
  //       the module made again after a trap (37.3 KB measured)                                               +0.1
  // 42.5 the grid module's glue grown by the grids' task (its futures), imported for the street wind until slice 22.5
  //      moves it (40.5 KB measured)                                                                      +3.3
  // 37.9 the street wind out of the basemap workers (slice 22.5), the grid module's glue with it (36.1 KB measured) -4.6
  // 26.0 the reprojected rasters' mosaics out of the workers (slices 13.4 and 13.6: the engine plans every grid, COG
  //      and NITF among them; `resample.ts` gone), 24.7 KB measured                                         -11.9
  // 22.8 the vector tiles of another grid recomposed in Rust (slice 13.5: `regrid.ts`, `clip.ts`, `mvt-writer.ts` and
  //      the geodesy module's glue out of the workers; 21.7 KB measured)                                       -3.2
  // 20.9 the geodesy module no longer loaded nor the page's CRSs registered (the messages `geodesy` and `crs` gone:
  //      nothing in a worker used them since slice 13), 19.9 KB measured                                      -1.9
  'basemap.worker.js': 20.9,
  /** The decoding jobs as a file for a page without decoding workers (`workers: false`), loaded by URL when its first
   * job is asked for; the same code as `decoder.worker.js`, plus the module that hands the jobs to the page */
  // 8.1  set when the page's decoding jobs became a file of their own, out of the viewer's and the demo's bundles
  //      (7.7 KB measured)
  // 9.3  the COLLADA module loaded, as in `decoder.worker.js` (8.9 KB measured)                     +1.2
  // 11   the IFC job, as in `decoder.worker.js` (10.5 KB measured)                                       +1.7
  // 14.4 a feature layer's file read, as in `decoder.worker.js` (13.7 KB measured)                         +3.4
  // 16   as decoder.worker.js (15.2 KB measured)                                                               +1.6
  // 17.4 as decoder.worker.js (16.6 KB measured)                                                              +1.4
  // 18.7 as `decoder.worker.js` (slice 27.2c; 17.8 KB measured)                                            +1.3
  // 25.9 as `decoder.worker.js` (slice 27.2b; 24.7 KB measured)                                            +7.2
  'decoder.page.js': 25.9,
} as const;

const root = join(import.meta.dir, '../..');
const dist = join(root, 'packages/typescript/dist');

/** Each file's raw and gzipped size, read and compressed once: the modules are measured in all and by folder */
const sizes = new Map<string, { raw: number; gzip: number }>();

const sizeOf = (file: string) => {
  const known = sizes.get(file);

  if (known) return known;

  const bytes = readFileSync(join(dist, file));
  const size = { raw: bytes.length, gzip: Bun.gzipSync(bytes, { level: 9 }).length };

  sizes.set(file, size);

  return size;
};

const measure = (files: string[]): { raw: number; gzip: number } =>
  files.map(sizeOf).reduce((a, b) => ({ raw: a.raw + b.raw, gzip: a.gzip + b.gzip }), { raw: 0, gzip: 0 });

const kb = (bytes: number) => `${(bytes / 1024).toFixed(1)} KB`;

/** Prints the modules' gzipped size folder by folder (`.` the top level), so that a growth shows where it is */
const printFolders = (modules: string[]) => {
  const folderOf = (file: string) => (file.includes('/') ? file.slice(0, file.indexOf('/')) : '.');
  const folders = [...new Set(modules.map(folderOf))].sort();

  folders.forEach((folder) => {
    const files = modules.filter((file) => folderOf(file) === folder);
    const { raw, gzip } = measure(files);

    console.log(
      `    ${`${folder} (${files.length})`.padEnd(20)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip`,
    );
  });
};

/** Prints the sizes against their budgets; false if one is over */
export const checkSizes = (): boolean => {
  const modules = [...new Bun.Glob('**/*.js').scanSync(dist)]
    .filter((file) => !file.endsWith('.worker.js') && file !== 'decoder.page.js' && !file.startsWith('wasm/'))
    .sort();
  const groups: Record<keyof typeof BUDGETS, string[]> = {
    'isard_webgpu_bg.wasm': ['isard_webgpu_bg.wasm'],
    'isard_points_bg.wasm': ['isard_points_bg.wasm'],
    'isard_potree_bg.wasm': ['isard_potree_bg.wasm'],
    'isard_tiles3d_bg.wasm': ['isard_tiles3d_bg.wasm'],
    'isard_sog_bg.wasm': ['isard_sog_bg.wasm'],
    'isard_draco_bg.wasm': ['isard_draco_bg.wasm'],
    'isard_ktx2_bg.wasm': ['isard_ktx2_bg.wasm'],
    'isard_collada_bg.wasm': ['isard_collada_bg.wasm'],
    'isard_ifc_bg.wasm': ['isard_ifc_bg.wasm'],
    'isard_vector_tiles_bg.wasm': ['isard_vector_tiles_bg.wasm'],
    'isard_archives_bg.wasm': ['isard_archives_bg.wasm'],
    'isard_nitf_bg.wasm': ['isard_nitf_bg.wasm'],
    'isard_military_symbols_bg.wasm': ['isard_military_symbols_bg.wasm'],
    'isard_regrid_bg.wasm': ['isard_regrid_bg.wasm'],
    'isard_grid_bg.wasm': ['isard_grid_bg.wasm'],
    'isard_coordinate_grids_bg.wasm': ['isard_coordinate_grids_bg.wasm'],
    'isard_services_bg.wasm': ['isard_services_bg.wasm'],
    isard_geodesy: ['wasm/isard_geodesy_wasm.js', 'wasm/isard_geodesy.js'],
    isard_geodesy_texts: ['wasm/isard_geodesy_texts_wasm.js', 'wasm/isard_geodesy_texts.js'],
    isard_features: ['wasm/isard_features_wasm.js', 'wasm/isard_features.js'],
    isard_map: ['wasm/isard_map_wasm.js', 'wasm/isard_map.js'],
    isard_imagery: ['wasm/isard_imagery_wasm.js', 'wasm/isard_imagery.js'],
    isard_panoramax: ['wasm/isard_panoramax_wasm.js', 'wasm/isard_panoramax.js'],
    isard_defense: ['wasm/isard_defense_wasm.js', 'wasm/isard_defense.js'],
    modules,
    bindings: ['wasm/isard_webgpu.js', 'wasm/isard_points.js'],
    'other bindings': [
      'wasm/isard_grid.js',
      'wasm/isard_coordinate_grids.js',
      'wasm/isard_services.js',
      'wasm/isard_tiles3d.js',
      'wasm/isard_sog.js',
      'wasm/isard_draco.js',
      'wasm/isard_ktx2.js',
      'wasm/isard_collada.js',
      'wasm/isard_potree.js',
      'wasm/isard_vector_tiles.js',
      'wasm/isard_archives.js',
      'wasm/isard_nitf.js',
      'wasm/isard_regrid.js',
    ],
    'decoder.worker.js': ['decoder.worker.js'],
    'basemap.worker.js': ['basemap.worker.js'],
    'decoder.page.js': ['decoder.page.js'],
  };

  console.log('size (gzipped, against its budget: how much of it is used)');

  const overs = (Object.entries(groups) as [keyof typeof BUDGETS, string[]][]).flatMap(([name, files]) => {
    const { raw, gzip } = measure(files);
    const budget = BUDGETS[name] * 1024;
    const over = gzip > budget;
    const label = name === 'modules' ? `${files.length} modules` : name;
    const used = `${((gzip / budget) * 100).toFixed(1)} %`;

    console.log(
      `  ${label.padEnd(22)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip / ${kb(budget).padStart(10)} ${used.padStart(7)}${over ? '  OVER BUDGET' : ''}`,
    );

    if (name === 'modules') printFolders(files);

    return over ? [name] : [];
  });

  if (overs.length) {
    console.error(
      `Over budget: ${overs.join(', ')}. To raise a budget deliberately, see the head of scripts/build/size.ts`,
    );
  }

  return overs.length === 0;
};

if (import.meta.main && !checkSizes()) process.exit(1);
