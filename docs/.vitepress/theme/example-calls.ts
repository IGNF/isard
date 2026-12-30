/** What each function an example calls does, in words a reader who does not code follows (`ExampleCalls.vue`) */

/** What each function does, in plain words */
export const ACTIONS: Record<string, string> = {
  'GeoMap.create': 'Opens a map',
  addCircles: 'Draws points as circles',
  addCrsGrid: 'Draws the grid of a projection, its lines labelled',
  addCustomLayer: 'Draws its own 3D scene',
  addEffect: 'Changes the whole picture (a filter)',
  addExtrusions: 'Raises buildings in 3D',
  addFills: 'Colors areas',
  addFlow: 'Animates a wind or a current',
  addGeoPackage: 'Opens a GeoPackage file: its images and its shapes',
  addGround: 'Paints the ground with its own shader',
  addLineOfSight: 'Tells what one point sees of another',
  addLines: 'Draws lines',
  addMbtiles: 'Opens a file of map tiles (MBTiles)',
  addMgrsGrid: 'Draws the military grid (MGRS)',
  addMilitarySymbols: 'Places military symbols',
  addModels: 'Places 3D models',
  addNetwork: 'Draws a network of roads',
  addNitf: 'Opens an image file of the NITF format',
  addPanoramas: 'Shows street-level panoramas',
  addPhoto: 'Lays a photo over the scene',
  addPointCloud: 'Adds a point cloud',
  addProjectedImage: 'Projects an image onto the scene',
  addRaster: 'Adds an image layer (photos, maps, relief)',
  addShaderLayer: 'Draws its own shapes with its own shader',
  addSplats: 'Places a file of Gaussian splats',
  addSymbols: 'Writes labels and icons',
  addTacticalGraphics: "Draws a plan's lines and areas",
  addThreeLayer: 'Draws a three.js scene in the map',
  addTiles3d: 'Adds a 3D city or object',
  addVideo: 'Plays a video in the scene',
  addVolumes: 'Draws volumes in the air',
  followWfs: 'Follows a WFS as the map moves',
  readGrids: 'Reads weather data',
  lidarHdFiles: 'Finds the LiDAR HD files in view',
  play: "Runs the map's clock",
  report: 'Measures where the time goes',
  setTerrain: 'Adds the relief',
  addStreetWind: 'Computes the wind in the streets',
  vectorTiles: 'Adds a vector map',
  vectors: 'Draws the map as shapes (not images)',
  vpcFiles: 'Reads a virtual point cloud',
};

/** Who does a step: the page's TypeScript, a worker, the engine on the GPU, or another library */
export type Who = 'page' | 'engine' | 'decoding' | 'gpu' | 'three.js';

/** Each function, step by step: who does what, in plain words */
export const STEPS: Record<string, [Who, string, string?][]> = {
  'GeoMap.create': [
    ['page', 'sets up the map, its camera and the mouse and touch gestures'],
    ['gpu', 'draws the sky, the globe and the ground at each frame'],
  ],
  addRaster: [
    ['page', 'asks the server for the image tiles in view, finer as you zoom in'],
    ['gpu', 'drapes them over the ground, the relief included'],
  ],
  setTerrain: [
    [
      'decoding',
      'downloads the relief tiles and turns their pixels into heights',
      'decoder.worker.js · isard-layers (relief)',
    ],
    ['gpu', 'raises the ground to them, the images draped over'],
  ],
  vectorTiles: [
    ['decoding', 'downloads the vector tiles and reads their style', 'decoder.worker.js · isard_vector_tiles_bg.wasm'],
  ],
  vectors: [
    [
      'decoding',
      'cuts the vector tiles into shapes: areas, lines, buildings, labels',
      'decoder.worker.js · isard-layers · isard_vector_tiles_bg.wasm',
    ],
    ['gpu', 'draws the shapes in 3D, sharp at any zoom'],
  ],
  addLines: [
    ['engine', 'turns the lines into strips of triangles'],
    ['gpu', 'draws them with their width and color'],
  ],
  addCircles: [
    ['engine', 'places one circle at each point'],
    ['gpu', 'draws them all in one go'],
  ],
  addFills: [
    ['engine', 'cuts the areas into triangles'],
    ['gpu', 'colors them over the ground'],
  ],
  addExtrusions: [
    ['engine', 'raises each footprint into walls and a roof'],
    ['gpu', 'draws the buildings with light and shadows'],
  ],
  addSymbols: [
    ['engine', 'places the labels and icons so they do not overlap'],
    ['gpu', 'draws their text and images'],
  ],
  addTiles3d: [
    [
      'engine',
      'reads the tileset and picks the tiles the view needs, coarser far away',
      'isard-layers in isard_webgpu_bg.wasm',
    ],
    [
      'decoding',
      'downloads each tile and unpacks it: meshes, compressed geometry and textures',
      'decoder.worker.js · isard-layers · isard_tiles3d_bg.wasm',
    ],
    ['gpu', 'draws the tiles, the finer ones replacing the coarser'],
  ],
  addSplats: [
    [
      'decoding',
      'downloads the SOG file and decodes its images into millions of splats',
      'decoder.worker.js · isard-layers (sog) · isard_sog_bg.wasm',
    ],
    ['gpu', 'sorts the splats back to front and blends them'],
  ],
  addPointCloud: [
    [
      'engine',
      'reads the index of the file and picks the parts the view needs',
      'isard-layers (lidar) in isard_webgpu_bg.wasm',
    ],
    [
      'decoding',
      'downloads each part and decompresses its points (LAZ)',
      'decoder.worker.js · isard-layers (lidar) · isard_points_bg.wasm',
    ],
    ['gpu', 'draws the points with their colors'],
  ],
  addModels: [
    [
      'decoding',
      'downloads the 3D models and unpacks them',
      'decoder.worker.js · isard-layers · isard_tiles3d_bg.wasm',
    ],
    ['gpu', 'draws each copy where it is placed'],
  ],
  readGrids: [
    [
      'decoding',
      'reads the weather files (GRIB2, NetCDF) into grids of values',
      'decoder.worker.js · isard-layers · isard_grid_bg.wasm',
    ],
    ['gpu', 'colors the map from them'],
  ],
  addFlow: [['gpu', 'moves thousands of particles along the wind, on the graphics card']],
  addGround: [['gpu', "paints the ground with the example's own shader"]],
  addNetwork: [
    ['engine', 'cuts the network into pieces it can show or hide quickly'],
    ['gpu', 'draws the roads with their widths'],
  ],
  addPanoramas: [
    ['page', 'downloads the photos around the camera'],
    ['gpu', 'draws them as a sphere you look out from'],
  ],
  addPhoto: [
    ['page', 'downloads the photo and the camera it was taken from'],
    ['gpu', 'projects it onto the scene'],
  ],
  addCustomLayer: [['three.js', "draws its own scene with the map's graphics card and camera"]],
  addStreetWind: [
    [
      'decoding',
      'lays the streets and buildings on a grid and works out the wind between them',
      'decoder.worker.js · fields/street_wind.rs',
    ],
    ['gpu', 'animates it along the streets'],
  ],
  lidarHdFiles: [
    [
      'decoding',
      'finds the LiDAR HD files over the view in the vector tiles of their footprints',
      'isard-layers · lidar/files',
    ],
  ],
  vpcFiles: [
    [
      'engine',
      'reads the virtual point cloud (VPC) and opens the files it gathers in view',
      'isard-layers · lidar/files',
    ],
  ],
  play: [
    ['page', 'moves the time on each frame, and tells the layers that follow it', 'map/clock.ts'],
    [
      'engine',
      "shows what follows the time: another time's tiles over the old ones, models along their paths",
      'isard-bindings-engine · cartography/raster.rs · city/models.rs',
    ],
  ],
  report: [
    ['page', 'records the frames, the downloads and the stalls for a few seconds', 'map/report.ts'],
    ['gpu', 'times each layer on the graphics card', 'isard-bindings-engine · engine/timing.rs'],
    ['page', 'names what holds the map back, and what to do', 'map/report.ts'],
  ],
  addCrsGrid: [
    ['page', 'works out the lines and the labels the view needs, at a step that suits the zoom'],
    ['gpu', 'draws them over the ground'],
  ],
  addMgrsGrid: [
    ['page', 'works out the squares and the labels the view needs, finer as you zoom in'],
    ['gpu', 'draws them over the ground'],
  ],
  addEffect: [['gpu', "passes the finished picture through the example's own shader"]],
  addGeoPackage: [
    ['page', 'reads the parts of the file the view needs, not the whole file', 'isard_archives_bg.wasm'],
    ['gpu', 'draws its images over the ground, its shapes above'],
  ],
  addMbtiles: [
    ['page', 'reads the tiles in view from the file', 'isard_archives_bg.wasm'],
    ['gpu', 'draws them over the ground'],
  ],
  addNitf: [
    ['page', "reads the file's description, then the blocks of the images in view", 'isard_nitf_bg.wasm'],
    ['gpu', 'draws them over the ground'],
  ],
  addLineOfSight: [
    ['engine', 'looks along the line for the first thing in the way: relief, buildings, models'],
    ['gpu', 'draws the part seen and the part hidden in two colors'],
  ],
  addMilitarySymbols: [
    ['page', 'draws each kind of symbol once, as an image'],
    ['gpu', 'draws them at their points'],
  ],
  addTacticalGraphics: [
    ['page', 'works out the lines, areas and arrows of the plan', 'isard_defense_bg.wasm'],
    ['gpu', 'draws them over the ground'],
  ],
  addProjectedImage: [
    ['page', 'downloads the image'],
    ['gpu', 'projects it onto the scene as a slide projector does, hidden where it does not reach'],
  ],
  addVideo: [
    ['page', "plays the video in the browser's own player"],
    ['gpu', 'projects each picture of it onto the scene'],
  ],
  addShaderLayer: [['gpu', "draws the example's shapes with its own shader"]],
  addThreeLayer: [['three.js', "draws its scene with the map's graphics card and camera"]],
  addVolumes: [
    ['engine', 'builds the walls, floor and ceiling of each volume'],
    ['gpu', 'draws them, see-through, among the rest of the scene'],
  ],
  followWfs: [
    ['page', 'asks the server for the shapes in view, again each time a move ends', 'map/follow.ts'],
    ['gpu', 'draws them'],
  ],
};
