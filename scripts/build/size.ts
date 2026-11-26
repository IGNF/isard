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
  // 726.8 tiles lifted to the relief's top under them (`select_lifted`): summits rising from under the screen   +2.2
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
  // 781.8 the projections of crates/geodesy, the SDK's too (#499): any ellipsoid, Krüger to the sixth order summed
  //       by Clenshaw's recurrence, the latitude back by Newton's steps                                          +1.0
  // 782.2 the page's effects listed by the scene and described in the core (#529, step 5: Metal draws them too)    +0.4
  // 782.3 the renderers in crates/renderers/ (#529): the panics' source paths a few bytes longer                  +0.1
  // 783.1 the frame walked from its graph's order (`graph::ORDER`, #529, step 6): a node at a time            +0.8
  // 783.2 a raster source's tiles in the scene (`isard_scene::raster::RasterTiles`, #529, step 7)              +0.1
  // 783.5 the circle layers in the scene (`isard_scene::data::circles`, `Material::Circles`, #529, step 8)        +0.3
  // 785.4 the line layers in the scene (`isard_scene::data::lines`, `Material::Lines`, #529, step 8)            +1.9
  // 785.7 the network and the flows in the scene (`isard_scene::networks`, `isard_scene::weather`, #529, step 8)  +0.3
  // 782.1 lowered: a draw's groups made by one function, not a copy per layer type (`render::draw::groups_of`)  -3.7
  // 783.4 the splats sorted and projected from the scene's dispatches (`isard_core::draw::compute`,
  //       `isard_scene::city::splats`: their order, their rules every backend's; #529, step 8: Metal sorts them too) +1.3
  // 783.8 the point clouds shared with the native build: a point picked and a cloud's description as Rust values  +0.4
  // 785.0 the point clouds' points and EDL in the scene (`isard_scene::lidar::points`, `Material::Points`, `Material::Edl`,
  //       `Pass::Offscreen`, #529, step 8)                                                                  +1.2
  // 785.6 the clipping volume in the core (`isard_core::analysis::clip`), every backend's; `Material::clipped`     +0.6
  // 786.1 the point clouds' review: their look, node and loading one implementation each (`Look::of`, `Draw::of`,
  //       `NodeLoad`), a whole small file's part shared; the 3D Tiles cut by the clipping volume again        +0.5
  // 789.3 a point cloud's CRS read by the engine from its file (`isard_geodesy::wkt`: the WKT, a proj4 definition, an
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
  // 815.6 materials described at run time in the core (`isard_core::draw::custom`: interned, counted, their pipelines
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
  'isard_webgpu_bg.wasm': 827.6,
  /** The engine through wgpu's WebGL2 fallback, loaded where a browser has no WebGPU only (wgpu's GL backend and naga's
   * GLSL output: much larger) */
  // 1564 set at the switch from the WebGL2 engine (#146): 1489.8 KB measured
  // 1568 models' animations: their rigs read and posed, the skinned pipelines                           +3.2
  // 1573 videos thrown onto the scene: the projectors' depths and pass                                        +5.2
  // 1576 videos on quads in space: their pipeline                                                          +2.2
  // 1584 lines of sight: the probe looking along a line, its ends on the surfaces drawn, the lines drawn   +7.2
  // 1586 models culled: the instances the camera and the sun can show picked, drawn in place of all        +3.8
  // 1591 the relief round a viewshed's observers: its tiles loaded and drawn in their cubes, wherever the view +5
  // 1592 the relief along the lines of sight, a source slowing down when its server throttles                    +0.6
  // 1593 models under 2 pixels left out (their size in each view)                                                +0.1
  // 1595 custom layers drawn by the page's own WebGL, the fallback's first: its canvas copied, its depth tested  +2
  // 1595.5 a source's requests halved when they hang (a slow link)                                         +0.1
  // 1599 vector tiles out of view kept on the GPU; the GL backend's texture levels set only when they change     +3.5
  // 1607.5 EPT point clouds: its ept.json and hierarchy files read, its nodes' files asked of the workers +8
  // 1612  Potree 2.0: its metadata and hierarchy chunks read, its nodes asked of the workers +4
  // 1613  the relief past the edge of its coverage: the ground served goes on, a tile not served its ancestor's +0.4
  // 1616  the world again on each side when the flat view is wider (its copies drawn)                          +2.6
  // 1620.5 Potree 1.x: its cloud.js and hierarchy files read, its nodes' files asked of the workers         +4.1
  // 1622.5 custom layers picked: their picking pass where they drew, at their depth (its shader)           +2
  // 1623  an orthographic camera: its projection, the tiles and labels at the scale of the center           +0.1
  // 1624  the world's copies picked, the squares of a layer seen on a copy kept                                +0.8
  // 1625  the fills' patterns over the relief on the globe: the ground under a pixel found on the sphere (#255) +0.6
  // 1630.5 the polar caps of the rasters whose grid reaches the poles (#252)                                 +5
  // 1634  a flat view in Lambert-93 and the CC zones (#316)                                              +3.1
  // 1640.5 effects over the frame (#182)                                                              +6.4
  // 1643.5 the effects read the features' ids (#182)                                                    +3
  // 1646  the fills over the relief: each pixel's feature found before the frame (#351)                 +2.2
  // 1646.5 the page's check of the engine's requests, on a closed network (`setAllowedOrigins`, #262)     +0.2
  // 1650  the models' morph targets: their weights in the rig, the vertices blended again (#277)         +3.2
  // 1653.5 a flat view in a UTM zone: the transverse Mercator, its series around the center (#252)      +3.5
  // 1654  the shaders aired out: their blank lines in the module's text                              +0.1
  // 1663  shader layers: the page's geometry and WGSL through the engine's pipelines, solid and picked (#254) +8.7
  // 1665.5 the WebGL2 fallback's splats sorted in the decoding workers: their centers sent once, the order back       +2.5
  // 1667  tiles lifted to the relief's top under them (`select_lifted`): summits rising from under the screen  +1.5
  // 1667.5 labels matched across tiles of other levels (their boxes, their anchors near): no blinking        +0.3
  // 1677  immersive sessions (`renderXr`, #185): each eye drawn, laid into the session layer's framebuffer      +8.5
  // 1678  a coverage volume (#264): the camera's rays marched through the observers' reach, a haze over the frame  +1
  // 1682.2 volumes between a floor and a ceiling (#265): prisms over the ground or the sea, their table, shaders +4.2
  // 1685.2 a GeoJSON fill's prisms held to the ground under each square of its grid (#251)                   +3
  // 1685.8 polar stereographic views (#252): the polar conic, a projected plane's tiles drawn as a grid      +0.6
  // 1687.7 labels matched in a grid of their anchors, a hasher of small keys                                +1.9
  // 1688.1 a label shown held against one it only just overlaps                                            +0.4
  // 1688.5 a block of a network's grid inside the frustum whole taken at once                                    +0.4
  // 1690.2 tiles held split near their size (`tiles::Previous`), weighed against the view's real axis            +1.7
  // 1690.4 a point cloud's vertical offset (`verticalOffset`)                                                    +0.2
  // 1691  the eye kept above the relief (`collisions`, #414)                                                     +0.6
  // 1694  the eye held before the buildings (`collisions: { buildings }`, its arm and what stands round it)    +2.9
  // 1694.5 a line's piece in relief in as many parts as the relief bends along it (`strip_point`)                +0.5
  // 1696  3D Tiles measured by their oriented boxes (`Bounds`), a download kept a while out of view              +1.5
  // 1696.2 a 3D Tiles mesh's indices in 16 bits where its vertices fit (`short_indices`)                         +0.2
  // 1696.6 an ADD tile's children left out where it meets the error; a download in its grace takes no turn       +0.4
  // 1697.2 3D Tiles' levels flown through skipped in a flight (`Refinement::flight`)                             +0.6
  // 1698.1 the buildings drawn nearest first (`nearest_first_into`)                                              +0.9
  // 1699.3 a 3D Tiles mesh's vertices quantized, 12 bytes in place of 20 (`Quantization`, #426)                  +1.2
  // 1701.1 3D Tiles changes of level faded, dithered (`tiles3d::fade`, #428)                                    +1.8
  // 1702.5 the controllers' rays drawn in an immersive session's eyes (`engine::xr`, #185)                     +1.4
  // 1704.5 fills over the relief: each pixel's feature by its ground point in its square's triangles (#351)    +2.0
  // 1713.2 a vector style's data-driven fills over the relief: each pixel's color by its ground point (#351)   +8.7
  // 1714.0 an immersive session's controller picking what its ray points at (`requestPickXr`, #185)            +0.8
  // 1715.5 the 3D Tiles' tiles kept on the CPU as decoded, uploaded again from there (#448)                    +1.5
  // 1715.9 the eyes' targets of `engine::xr` shared with WebGPU's (#185)                                       +0.4
  // 1718.1 a pipeline's program read at its first use, not waited for (`vendor/wgpu-hal`)                      +2.2
  // 1722.9 labels placed over several frames while the camera moves (`Stepping`)                               +4.8
  // 1724.3 the sorted lines' buckets drawn, their shader (`vectors::sort`, #424)                               +1.4
  // 1724.9 the GeoJSON lines' buckets drawn (#424)                                                             +0.6
  // 1665.0 built without wgpu's WebGPU backend, which it never uses: 1661.3 KB measured                       -59.9
  // 1666.3 the extrusions' draw list encoded by the backend (`render::draw`: its store, its materials, #501)  +1.3
  // 1666.6 the page's effects listed by the scene and described in the core (#529, step 5)                   +0.3
  // 1666.9 the scene's depths made through the GPU's memory port (`Gpu::target`, #529, step 5)               +0.3
  // 1667.3 the frame walked from its graph's order (`graph::ORDER`, #529, step 6)                          +0.4
  // 1667.6 a raster source's tiles in the scene (`isard_scene::raster::RasterTiles`, #529, step 7)         +0.3
  // 1668.7 the line layers in the scene (`isard_scene::data::lines`, `Material::Lines`, #529, step 8)          +1.1
  // 1669.3 the fill and volume layers in the scene (`isard_scene::data::{fills, volumes}`, #529, step 8)      +0.6
  // 1670.0 the network in the scene (`isard_scene::networks::network`, `Material::Network`, #529, step 8)          +0.7
  // 1670.2 the flows and the symbols in the scene (`isard_scene::weather`, `cartography::symbols`, #529, step 8)    +0.2
  // 1670.7 the models in the scene (`isard_scene::city::models`, `Material::Models`, #529, step 8)               +0.5
  // 1667.6 lowered: a draw's groups made by one function, not a copy per layer type (`render::draw::groups_of`) -3.2
  // 1667.8 the 3D Tiles' loading shared with the native build (a tile's decoded mesh boxed in its arrival)       +0.2
  // 1668.6 images given whole through the GPU's port (`Gpu::compressed`), the features' colors and the decoded tiles'
  //        cache shared with the native build                                                                  +0.8
  // 1661.6 lowered: WebGPU's sort and projection of the splats out of the fallback, which never ran them; its sort
  //        on the CPU keeps the scene's rules (`isard_scene::city::splats`)                                     -7.0
  // 1662.1 the point clouds shared with the native build: a point picked and a cloud's description as Rust values +0.5
  // 1664.4 the point clouds' points and EDL in the scene (`isard_scene::lidar::points`, `Material::Points`,
  //        `Material::Edl`, `Pass::Offscreen`, #529, step 8)                                                    +2.3
  // 1665.0 the point clouds' review: their look, node and loading one implementation each (`Look::of`, `Draw::of`,
  //        `NodeLoad`), a whole small file's part shared; the 3D Tiles cut by the clipping volume again       +0.6
  // 1669.8 a point cloud's CRS read by the engine from its file (`isard_geodesy::wkt`), the browser's and the native
  //        engine's                                                                                           +4.8
  // 1670.4 a point cloud's default classes and ramp in the engine (`isard_lidar::style`)                       +0.6
  // 1681.8 a cloud cut in files following the camera in the engine (`isard_lidar::files`)                      +11.4
  // 1682.3 the blocks' triangles turned out by their faces' normals                                     +0.5
  // 1687.7 the frame drawn from the scene's graph (`isard_scene::graph::walk`)                                 +5.4
  // 1687.9 the engine's crate (isard-engine), the trait cut in two                                           +0.2
  // 1688.8 the layers' own lists in the frame graph, the off-frame node drawn from the walk                 +0.9
  // 1689.0 the scene's layers held through isard-engine's SceneLayer, the wrappers' state forwarded           +0.2
  // 1689.3 the vector tiles held through SceneLayer                                                            +0.3
  // 1691.1 the raster sources' loading in isard-engine, the polar caps the backend's                           +1.8
  // 1691.2 the map's layers and budgets in isard-engine (`isard_engine::map::Layers`)                         +0.1
  // 1692.0 the map's ground and the frame's preparation in isard-engine (`Map::prepare_slots`)                 +0.8
  // 1692.3 the map's API in isard-engine, wgpu's JavaScript API calling it                                  +0.3
  // 1695.0 materials described at run time in the core, any backend's                                       +2.7
  // 1701.0 the page's shader layers the scene's custom layer, its inputs declared by the core                 +6.0
  // 1701.6 the probes in isard-engine, wgpu drawing them alone                                               +0.6
  // 1704.7 the 3D Tiles layer's loading in isard-engine, wgpu's part its uploads and the fallback's sorts      +3.1
  // 1705.1 a WebGPU exception caught where the 3D Tiles' pipelines are made                                 +0.4
  // 1705.9 the backdrop's materials in a layout each, of their uniforms' size                                 +0.8
  'isard_webgl2_bg.wasm': 1705.9,
  /** The point cloud module (the LAZ decoder of COPC), loaded by the decoding workers with the first point cloud */
  // 58.5  EPT's nodes: whole LAS and LAZ files of LAS 1.0 to 1.4, point formats 0 to 3 (their LAZ codecs)    +12
  // 60    Potree 2.0's DEFAULT nodes decoded                                                              +1.3
  // 64.6  laz 0.14: a COPC chunk decoded 1.4 to 3 times as fast (native, 61.5 KB measured)               +4.6
  // 68.3 the files of LiDAR HD's tiles read from their vector tiles (`readLidarHdTile`): the engine carries no vector
  //      tile decoder                                                                                         +3.7
  'isard_points_bg.wasm': 68.3,
  /** The Potree module (the point cloud module with Brotli and its dictionary: Potree 2.0's BROTLI nodes), loaded by the
   * decoding workers with the first BROTLI node only */
  // 141  set with Potree 2.0's BROTLI nodes: the point cloud module and Brotli (its dictionary 120 KB raw)
  // 146.1 brotli-decompressor 6: Potree 2.0's BROTLI nodes decoded twice as fast (the iTowns lion, wasm: 277 ms, not 575) +5.1
  // 155.3 laz 0.14, the point cloud module's (147.9 KB measured)                                          +9.2
  'isard_potree_bg.wasm': 155.3,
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
  'isard_tiles3d_bg.wasm': 99.5,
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
  'isard_sog_bg.wasm': 163.8,
  /** The Draco module (the 3D Tiles module with Draco geometry decoded: draco-core), loaded by the decoding workers with
   * the first tile of Draco geometry, in place of Google's decoder (gstatic.com) */
  // 199.1 set with the module: 189.6 KB measured, the 3D Tiles module's 99.4 and draco-core's
  'isard_draco_bg.wasm': 199.1,
  /** The KTX2 module (the 3D Tiles module with KTX2 images transcoded: basisu), loaded by the decoding workers with the
   * first KTX2 image, in place of three.js's Basis transcoder (jsDelivr) */
  // 633.9 set with the module: 603.7 KB measured, the 3D Tiles module's 99.4 and basisu's, all its sources and targets
  //       (three.js's C++ transcoder was about 220 KB, but its embind needed `'unsafe-eval'` and a CDN)
  // 420.0 basisu trimmed to glTF's sources (ETC1S, UASTC LDR: `KHR_texture_basisu`) and the targets read: its HDR and
  //       XUASTC sources, its PVRTC, ATC and FXT1 targets behind features left off (vendor/basisu)       -213.9
  'isard_basis_bg.wasm': 420.0,
  /** The tessellation module (the vector tiles of `vectors()` triangulated and their lines cut, as the engine would on
   * the main thread), loaded by the basemap workers with the first tile of geometry */
  // 36  buildings extruded there too (earcut's roofs, the walls)                                  +2.5
  // 37  bends of the lines' pieces (for their joins and offset)                                   +0.6
  // 38  buildings' roofs                                                                          +5.7
  // 44  roofs over concave outlines                                                               +2.7
  // 51.5 earcut 0.4.12: its holes bridged through an index of chunks (faster on many holes), more code   +4.3
  'isard_tess_bg.wasm': 51.5,
  /** The grid module (GRIB2 and NetCDF files read into grids, `map.readGrids`), loaded by the basemap workers with the
   * first file: most of it the standard library's formatting and parsing of numbers (CF dates, the grids' JSON) */
  // 59  wind of a city's streets (the buildings on a grid, the potential flow round them)         +7
  // 66  GRIB2's CCSDS packing (AROME's, ECMWF's open data)                                        +2.4
  // 68.5 NetCDF's records and GRIB2's packings bounded by their data, NetCDF's longitudes going west    +1.5
  'isard_grid_bg.wasm': 70.5,
  /** The geodesy module (crates/geodesy: the projections of the built-in CRSs, `geodesy/crs.ts` on it), embedded in
   * base64 in a module of the package and compiled at its import, with its bindings */
  // 32  set at the single implementation of the projections (#499): 30.4 KB measured (20 KB of WebAssembly, 27
  //     in base64, its bindings 3)
  isard_geodesy: 32,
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
  bindings: 42.2,
  /** The other modules' bindings in dist/wasm (wasm-bindgen): the WebGL2 fallback's, imported on the main thread where a
   * browser has no WebGPU, the grid module's, and those the workers bundle a copy of (3D Tiles, SOG, Potree,
   * tessellation) */
  // 56   set when the package's modules were all counted (#510): 53.3 KB measured, 35.9 of it the fallback's
  // 64   the Draco and KTX2 modules' bindings (isard's own decoders in place of Google's and three.js's)    +8.0
  'other bindings': 64,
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
  'decoder.worker.js': 8.7,
  /** The basemap worker (vector tiles rasterized, cut and styled; labels, trees, relief) */
  // 8.6   raster layers of a style, flat extrusions, line gaps, zoom expressions of text sizes
  // 9.2   PNG relief decoded, equirectangular rasters reprojected                                 +1.3
  // 11    icons of the labels                                                                     +0.7
  // 11.8  PMTiles archives (`pmtiles://` sources)                                                 +1.6
  // 13.5  polygons of vector tiles for extrusions                                                 +0.4
  // 14    fills and lines of the vector tiles cut for the engine                                  +1.2
  // 15.5  bindings of the tessellation module                                                     +1.1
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
  'basemap.worker.js': 37.2,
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
    .filter((file) => !file.endsWith('.worker.js') && !file.startsWith('wasm/'))
    .sort();
  const groups: Record<keyof typeof BUDGETS, string[]> = {
    'isard_webgpu_bg.wasm': ['isard_webgpu_bg.wasm'],
    'isard_webgl2_bg.wasm': ['isard_webgl2_bg.wasm'],
    'isard_points_bg.wasm': ['isard_points_bg.wasm'],
    'isard_potree_bg.wasm': ['isard_potree_bg.wasm'],
    'isard_tiles3d_bg.wasm': ['isard_tiles3d_bg.wasm'],
    'isard_sog_bg.wasm': ['isard_sog_bg.wasm'],
    'isard_draco_bg.wasm': ['isard_draco_bg.wasm'],
    'isard_basis_bg.wasm': ['isard_basis_bg.wasm'],
    'isard_tess_bg.wasm': ['isard_tess_bg.wasm'],
    'isard_grid_bg.wasm': ['isard_grid_bg.wasm'],
    isard_geodesy: ['wasm/isard_geodesy_wasm.js', 'wasm/isard_geodesy.js'],
    modules,
    bindings: ['wasm/isard_webgpu.js', 'wasm/isard_points.js'],
    'other bindings': [
      'wasm/isard_webgl2.js',
      'wasm/isard_grid.js',
      'wasm/isard_tiles3d.js',
      'wasm/isard_sog.js',
      'wasm/isard_draco.js',
      'wasm/isard_basis.js',
      'wasm/isard_potree.js',
      'wasm/isard_tess.js',
    ],
    'decoder.worker.js': ['decoder.worker.js'],
    'basemap.worker.js': ['basemap.worker.js'],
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
