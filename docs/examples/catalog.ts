/**
 * The examples, one entry each: the source of the gallery (`/examples/`), the sidebar, the examples' own index
 * (`examples/index.html`, `examples/README.md`, written by `bun run docs:examples`) and the thumbnails' script. An
 * example added: its folder in `examples/`, its page in `docs/examples/<slug>.md`, its entry here, then
 * `bun run docs:examples` and `bun run docs:thumbs <slug>`.
 */

/** The gallery's groups, in their order */
export const CATEGORIES = [
  'Getting started',
  'Basemaps',
  'Relief and rasters',
  'Data layers',
  'Services and access',
  '3D city',
  '3D Tiles',
  'Point clouds',
  'Models in the scene',
  'Street level',
  'BIM and indoor',
  'Simulations',
  'Measures and analyses',
  'Comparing two states',
  'Performance',
] as const;

export type Category = (typeof CATEGORIES)[number];

export interface Example {
  /** Its folder in `examples/` and its page's name */
  slug: string;
  title: string;
  category: Category;
  /** What it shows, a line (markdown's code spans allowed) */
  description: string;
  /** The version of isard it came with (none: not released yet) */
  since?: string;
  /** Words it is also found by, besides its title, description, category and the API it calls */
  tags?: string[];
}

export const EXAMPLES: Example[] = [
  {
    slug: 'basic',
    title: 'A map',
    category: 'Getting started',
    since: '0.1.0',
    description: 'The vector basemap, controls, a draggable marker and its popup',
  },
  {
    slug: 'globe',
    title: 'The globe',
    category: 'Getting started',
    since: '0.1.1',
    description: 'Turning in its atmosphere, a flight to a click',
  },
  {
    slug: 'globe-ign',
    title: 'Globe IGN',
    category: 'Getting started',
    since: '1.3.0',
    description:
      "Orthophotos, relief, PLAN IGN's vector tiles kept as vectors, its labels, buildings; scale, minimap, search",
  },
  {
    slug: 'stops',
    title: 'Stops on a line',
    category: 'Getting started',
    since: '1.2.0',
    description: 'React only: stops added by clicks, markers with their popups of JSX',
  },
  {
    slug: 'camera-controls',
    title: 'Camera controls',
    category: 'Getting started',
    since: '2.32.0',
    description: 'Each gesture on or off, its speed; a free flight on the keyboard at street level',
  },
  {
    slug: 'map-description',
    title: 'A map in JSON',
    category: 'Getting started',
    since: '2.37.0',
    description: 'The whole map in one JSON file: its layers by URL and expressions, its controls; setSpec and toSpec',
  },
  {
    slug: 'xr',
    title: 'Immersive views',
    category: 'Getting started',
    description: 'Paris in a headset at 1:1, or on a table at 1:2000 (WebXR)',
  },
  {
    slug: 'vector',
    title: 'Vector basemaps',
    category: 'Basemaps',
    since: '0.1.0',
    description: "OpenFreeMap's styles, a restyled subset, the water drawn as geometry",
  },
  {
    slug: 'moon',
    title: 'The Moon',
    category: 'Basemaps',
    since: '0.2.0',
    description: "Another body: the LRO mosaic reprojected over LOLA's relief, the Apollo sites, its craters in 3D",
  },
  {
    slug: 'mars',
    title: 'Mars',
    category: 'Basemaps',
    since: '0.2.0',
    description: "A body with an atmosphere: its dusty halo, the Viking mosaic over MOLA's relief, Olympus Mons in 3D",
  },
  {
    slug: 'relief',
    title: 'Relief and a ground shader',
    category: 'Relief and rasters',
    since: '0.1.0',
    description: 'Your WGSL over the mountains',
  },
  {
    slug: 'shader-layer',
    title: 'A shader layer',
    category: 'Relief and rasters',
    since: '2.32.0',
    description: 'Columns instanced by your WGSL, solid and picked',
  },
  {
    slug: 'relief-sources',
    title: 'A relief of several sources',
    category: 'Relief and rasters',
    since: '2.12.0',
    description:
      "The IGN's terrain model, France only, composed over the worldwide Terrain Tiles beyond the border at the Mont Blanc; a pit dug within a polygon",
  },
  {
    slug: 'dted',
    title: 'Elevations from DTED',
    category: 'Relief and rasters',
    description: "The Mont Blanc's relief read from a DTED level 1 cell, over the Terrain Tiles beyond its degree",
  },
  {
    slug: 'mbtiles',
    title: 'Tiles in MBTiles',
    category: 'Relief and rasters',
    description:
      "Briançon carried in two MBTiles files read in place by range requests: PLAN IGN's images, OpenFreeMap's vector tiles",
  },
  {
    slug: 'geopackage',
    title: 'A GeoPackage',
    category: 'Relief and rasters',
    description:
      'Briançon in one file read in place: PLAN IGN in its Lambert-93 tile grid, reprojected, and the forts as features',
  },
  {
    slug: 'nitf',
    title: 'NITF images',
    category: 'Relief and rasters',
    description:
      'Briançon in NITF files: a CADRG-like frame of PLAN IGN (vector quantization), or the ortho in JPEG blocks',
  },
  {
    slug: 'cog',
    title: 'Cloud-Optimized GeoTIFF',
    category: 'Relief and rasters',
    since: '2.11.0',
    description:
      'The Mont Blanc from two Cloud-Optimized GeoTIFFs read by range requests: a Sentinel-2 image in UTM over the Copernicus DEM as relief, or its altitudes colored',
  },
  {
    slug: 'raster-mask',
    title: 'A raster within an area',
    category: 'Relief and rasters',
    since: '2.15.0',
    description:
      'The coastal chart of the SHOM and the IGN at sea, the orthophotos on land around Saint-Malo, the chart masked by the communes of the coast',
  },
  {
    slug: 'time-series',
    title: 'A map in time',
    category: 'Relief and rasters',
    since: '2.16.0',
    description:
      "The IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to Disneyland Paris and Val d'Europe, a time control running the clock",
  },
  {
    slug: 'geojson',
    title: 'GeoJSON layers',
    category: 'Data layers',
    since: '0.1.0',
    description: 'Fills by value, outlines, labels, picking',
  },
  {
    slug: 'lambert93',
    title: 'Lambert-93 data',
    category: 'Data layers',
    since: '0.3.0',
    description: 'PLAN IGN reprojected from Lambert-93, a WFS in EPSG:2154, a GPX file',
  },
  {
    slug: 'polar',
    title: 'A polar view',
    category: 'Data layers',
    description: "Greenland flat in NSIDC's polar stereographic projection (EPSG:3413), its grid in kilometres",
  },
  {
    slug: 'mgrs',
    title: 'Positions in MGRS',
    category: 'Data layers',
    description: "The MGRS grid, the pointer's position in MGRS, one typed in the search box",
  },
  {
    slug: 'airspace',
    title: 'Airspace volumes',
    category: 'Data layers',
    description:
      "A control zone, a terminal area to FL 115, a restricted area and a corridor over Grenoble's relief; range rings; a flight tested against them",
  },
  {
    slug: 'military',
    title: 'A tactical situation',
    category: 'Data layers',
    description:
      'Units as their military symbols, a boundary, a phase line, axes of advance, an objective: codes in letters and in digits',
  },
  {
    slug: 'overseas',
    title: 'Overseas in UTM',
    category: 'Data layers',
    since: '2.32.0',
    description:
      'Guadeloupe, Martinique, French Guiana, Réunion, Mayotte each drawn flat in its own UTM zone, as the IGN maps them',
  },
  {
    slug: 'shapefile',
    title: 'A Shapefile',
    category: 'Data layers',
    since: '2.30.0',
    description: 'The communes around Lyon from a zipped Shapefile in Lambert-93; drop your own',
  },
  {
    slug: 'network',
    title: 'Travel times on hover',
    category: 'Data layers',
    since: '0.1.0',
    description: 'A network recolored at every move',
  },
  {
    slug: 'find-building',
    title: 'Find a building',
    category: 'Services and access',
    since: '2.5.0',
    description:
      'The building at an address found in the BD TOPO, framed, its tiles of Bâtiments 3D loaded to their finest level and the building found and colored there',
  },
  {
    slug: 'ogc-features',
    title: 'OGC API - Features',
    category: 'Services and access',
    since: '2.6.0',
    description:
      "The municipalities of a district of North Rhine-Westphalia from an OGC API - Features service, the district's only (a CQL2 filter)",
  },
  {
    slug: 'ogc-tiles',
    title: 'OGC API - Tiles',
    category: 'Services and access',
    since: '2.6.0',
    description:
      'A mosaic of images and its roads from OGC API - Tiles map and vector tilesets, read from their metadata',
  },
  {
    slug: 'ogc-grid',
    title: 'Vector tiles in another grid',
    category: 'Services and access',
    description: "Cologne's land use from an OGC API - Tiles tileset in UTM zone 32N, redrawn as Web Mercator tiles",
  },
  {
    slug: 'private-sources',
    title: 'Private sources',
    category: 'Services and access',
    since: '2.7.1',
    description:
      'A private stream of the Géoplateforme read with an account: its header on every request to the private streams (`setRequestHeaders`), the communes of the Métropole Nice Côte d’Azur colored by their forest',
  },
  {
    slug: 'closed-network',
    title: 'A closed network',
    category: 'Services and access',
    since: '2.31.0',
    description:
      "The map's requests kept on the network's servers (`setAllowedOrigins`), PLAN IGN from a folder gathered by `isard-assets`, OpenStreetMap's tiles refused",
  },
  {
    slug: 'vector-3d',
    title: 'A 3D vector map',
    category: '3D city',
    since: '1.3.0',
    description: 'Paris from a MapLibre style all as geometry: streets, water, raised buildings, trees, labels',
  },
  {
    slug: 'vector-night',
    title: 'Paris by night',
    category: '3D city',
    since: '1.3.0',
    description: 'The 3D vector map once the sun has set: lit windows, glowing streets',
  },
  {
    slug: 'trees',
    title: 'Trees',
    category: '3D city',
    since: '1.3.0',
    description:
      'The woods of the forest of Fontainebleau as 3D trees over the relief, scattered from the vector tiles',
  },
  {
    slug: 'ortho-city',
    title: "An ortho on the city's roofs",
    category: '3D city',
    since: '2.1.0',
    description: "The IGN's orthophotos draped on the roofs of a vector basemap's buildings around the Louvre",
  },
  {
    slug: 'buildings',
    title: 'Buildings',
    category: '3D city',
    since: '0.1.0',
    description: 'Raised to their height, colored by it',
  },
  {
    slug: 'wfs-tiles',
    title: 'A WFS followed',
    category: '3D city',
    since: '2.25.0',
    description: "The BD TOPO's buildings asked for tile by tile as the view moves",
  },
  {
    slug: 'tiles3d',
    title: '3D Tiles',
    category: '3D Tiles',
    since: '0.1.0',
    description: 'The Lille photomesh, or a tileset of any URL (`?url=`), framed once read',
  },
  {
    slug: 'tiles3d-features',
    title: '3D Tiles features',
    category: '3D Tiles',
    since: '0.8.0',
    description: 'Buildings picked with their properties, the layer tinted',
  },
  {
    slug: 'tiles3d-draco',
    title: '3D Tiles in Draco',
    category: '3D Tiles',
    description: '232 small tiles of the Lille photomesh around the Grand Place, their geometry compressed with Draco',
    tags: ['draco', 'KHR_draco_mesh_compression', 'compression', 'b3dm'],
  },
  {
    slug: 'batiments-3d',
    title: 'Bâtiments 3D',
    category: '3D Tiles',
    since: '1.8.0',
    description:
      "The IGN's buildings of France in 3D (a beta) over the 3D vector map, picked with their BD TOPO attributes",
  },
  {
    slug: 'batiments-3d-theme',
    title: 'Bâtiments 3D by an attribute',
    category: '3D Tiles',
    since: '2.19.0',
    description:
      "The IGN's buildings in 3D colored by their use, height or age (a thematic map, `featureColor`), recolored at run time, steady as the tiles refine",
  },
  {
    slug: 'ortho-roofs',
    title: 'An ortho on the roofs',
    category: '3D Tiles',
    since: '1.16.0',
    description:
      "The IGN's orthophotos draped on the roofs of Bâtiments 3D around the Opéra, the Plan IGN on the ground",
  },
  {
    slug: 'splats',
    title: 'Gaussian splats',
    category: '3D Tiles',
    since: '2.12.0',
    description:
      "A grain elevator captured as 2.8 million Gaussian splats in 3D Tiles (glTF KHR_gaussian_splatting, SPZ), each tile's splats blended back to front",
  },
  {
    slug: 'splats-paris',
    title: 'A square of Paris in splats',
    category: '3D Tiles',
    since: '2.13.1',
    description:
      '10 million Gaussian splats cut into 3D Tiles with levels of detail by `splats:tiles`, the detail the view needs drawn only',
  },
  {
    slug: 'pointcloud',
    title: 'Point clouds',
    category: 'Point clouds',
    since: '0.5.0',
    description: "Notre-Dame de Paris in the IGN's LiDAR HD, a COPC file read by range requests",
  },
  {
    slug: 'pointcloud-ept',
    title: 'An EPT point cloud',
    category: 'Point clouds',
    since: '2.25.0',
    description: "The USGS's LiDAR of Los Angeles, an Entwine Point Tile read by its ept.json",
  },
  {
    slug: 'pointcloud-potree',
    title: 'A Potree point cloud',
    category: 'Point clouds',
    since: '2.25.0',
    description: "iTowns' sample lion, a Potree 2.0 octree compressed by Brotli",
  },
  {
    slug: 'lidar-hd',
    title: 'LiDAR HD over France',
    category: 'Point clouds',
    since: '2.8.0',
    description:
      "The IGN's LiDAR HD over the whole of France, finer as you come down: one of its models shaded (the surface, the ground or the heights), then the points of the tiles around the center, opened as the camera moves",
  },
  {
    slug: 'vpc',
    title: 'A virtual point cloud',
    category: 'Point clouds',
    since: '2.11.0',
    description: 'Four tiles of LiDAR HD in the heart of Paris, four COPC files listed in a VPC and read as one',
  },
  {
    slug: 'models',
    title: 'glTF models',
    category: 'Models in the scene',
    since: '0.4.0',
    description: 'Wind turbines on the relief, vans, a morphing cube, picked',
  },
  {
    slug: 'model-paths',
    title: 'Models along paths',
    category: 'Models in the scene',
    since: '2.16.0',
    description:
      "A thousand vans driving loops of a few blocks in the 8th arrondissement at about 30 km/h, along OpenStreetMap's streets (one-way streets kept), walkers round the Arc de Triomphe, at the map's time; a van followed by the camera",
  },
  {
    slug: 'projected-image',
    title: 'A photo thrown onto the scene',
    category: 'Models in the scene',
    since: '2.18.0',
    description:
      'A photo of the Hôtel de Ville thrown onto the buildings from where it was taken, hidden where its camera does not see',
  },
  {
    slug: 'video',
    title: 'A video in the scene',
    category: 'Models in the scene',
    since: '2.17.0',
    description:
      'A video thrown onto the Hôtel de Ville from the middle of its square, hidden where the projector does not see, and on a screen standing in it',
  },
  {
    slug: 'drone-video',
    title: "A drone's video",
    category: 'Models in the scene',
    since: '2.21.0',
    description:
      'A drone following a truck on a highway, its video thrown onto the ground from the camera of each frame as its KLV metadata (MISB ST 0601) says, the map following the frame',
  },
  {
    slug: 'smithsonian',
    title: 'Space Shuttle Discovery',
    category: 'Models in the scene',
    since: '1.13.0',
    description:
      "The Smithsonian's scan (CC0, 150,000 triangles, 2048 px textures) at full size beside the hangar that keeps it, in the sun",
  },
  {
    slug: 'panels',
    title: '3D panels',
    category: 'Models in the scene',
    since: '0.8.0',
    description: 'Elements of the page standing in 3D, raised markers',
  },
  {
    slug: 'threejs',
    title: 'three.js in the map',
    category: 'Models in the scene',
    since: '0.4.0',
    description: 'A custom layer sharing the depth of the buildings',
  },
  {
    slug: 'panoramas',
    title: 'Panoramas',
    category: 'Street level',
    since: '0.8.0',
    description: 'Street-level images of Paris projected onto the buildings, a walk from one to the next',
  },
  {
    slug: 'panoramax',
    title: 'Panoramax',
    category: 'Street level',
    since: '1.6.0',
    description:
      'The open street-level photos of the IGN and OpenStreetMap France over Paris in 3D, each standing where it was taken',
  },
  {
    slug: 'panoramax-360',
    title: 'Panoramax 360°',
    category: 'Street level',
    since: '1.8.0',
    description: "A walk in Panoramax's 360° photos along the Louvre, each projected onto the city around",
  },
  {
    slug: 'ifc',
    title: 'IFC models',
    category: 'BIM and indoor',
    since: '1.6.0',
    description:
      'Two BIM models read from their IFC files (web-ifc): storey by storey as they are meshed, an element highlighted and its IFC properties shown on a click',
  },
  {
    slug: 'ifc-scene',
    title: 'A georeferenced BIM scene',
    category: 'BIM and indoor',
    since: '1.6.0',
    description:
      "buildingSMART's scene, one IFC file per discipline, each placed by its own IfcMapConversion: they fit together",
  },
  {
    slug: 'section-box',
    title: 'A section box',
    category: 'BIM and indoor',
    since: '2.2.0',
    description:
      "The KIT's FZK-Haus cut by a box, a cylinder or a prism on a polygon, inside it or outside it as in a BIM viewer, the walls' sections filled; its handles size and move it",
  },
  {
    slug: 'bim',
    title: 'A BIM building',
    category: 'BIM and indoor',
    since: '1.6.0',
    description: "A COLLADA model read into glTF in the page, set on the IGN's orthophotos and relief",
  },
  {
    slug: 'mall',
    title: 'Inside a shopping mall',
    category: 'BIM and indoor',
    since: '1.3.0',
    description:
      "Les 4 Temps at La Défense, its five floors stacked: shops, escalators, lifts, toilets, from OpenStreetMap's indoor data",
  },
  {
    slug: 'flood',
    title: 'Rising water',
    category: 'Simulations',
    since: '1.5.0',
    description:
      "The Seine rising through Paris over the IGN's terrain model, the floods of 2016 and 1910, the area under water",
  },
  {
    slug: 'wind',
    title: 'Wind',
    category: 'Simulations',
    since: '1.4.0',
    description:
      "The wind over the whole world through a day (NOAA's GFS, read from its GRIB2 file) as particles it carries, a clock for the hour",
  },
  {
    slug: 'wind-france',
    title: 'Wind over France',
    category: 'Simulations',
    since: '1.6.0',
    description: "Météo-France's AROME every 2.5 km (its GRIB2 file, CCSDS-packed), a clock through its hours",
  },
  {
    slug: 'wind-streets',
    title: 'Wind in the streets',
    category: 'Simulations',
    since: '1.4.0',
    description: "The model's wind through the streets around the Louvre, round the buildings, at the hour of a clock",
  },
  {
    slug: 'measure',
    title: 'Measure',
    category: 'Measures and analyses',
    since: '1.10.0',
    description:
      'Lengths in space between points clicked on the roofs of Bâtiments 3D and the relief, around the Tour Montparnasse',
  },
  {
    slug: 'profile',
    title: 'Elevation profile',
    category: 'Measures and analyses',
    since: '1.5.0',
    description: 'The relief along a line from Chamonix to the Aiguille du Midi, its chart linked to the map',
  },
  {
    slug: 'viewshed',
    title: 'Viewshed',
    category: 'Measures and analyses',
    since: '0.6.0',
    description: 'What can be seen from a point over the relief and the buildings (prototype)',
  },
  {
    slug: 'viewshed-mesh',
    title: 'Viewshed on a mesh',
    category: 'Measures and analyses',
    since: '0.7.0',
    description: 'The same over the textured mesh of Strasbourg (3D Tiles)',
  },
  {
    slug: 'line-of-sight',
    title: 'Lines of sight',
    category: 'Measures and analyses',
    since: '2.19.0',
    description:
      'From the Aiguille du Midi, whether the valley, the summits and Courmayeur past the massif are seen: lines green up to what stands in the way, red past it',
  },
  {
    slug: 'coverage',
    title: "A radar's coverage",
    category: 'Measures and analyses',
    since: '2.20.0',
    description:
      'From the Croix de Chamrousse, where an aircraft at an altitude over the valley of Grenoble is seen by a radar (green) or hidden by the relief (red); the volume it covers in space',
  },
  {
    slug: 'swipe',
    title: 'Swipe',
    category: 'Comparing two states',
    since: '0.8.0',
    description: "The orthophotos of 1950-1965 against today's, either side of a line",
  },
  {
    slug: 'swipe-mesh',
    title: 'Swipe on a mesh',
    category: 'Comparing two states',
    since: '1.3.0',
    description: 'The photomeshes of Strasbourg of 2018 and 2022, each on its side of the line',
  },
  {
    slug: 'effects',
    title: 'Effects over the frame',
    category: 'Comparing two states',
    since: '2.29.0',
    description: "The application's passes in WGSL: the buildings outlined from the depth, a grading",
  },
  {
    slug: 'perf-report',
    title: 'Performance report',
    category: 'Performance',
    since: '2.14.0',
    description:
      'What holds a map back (the GPU, the main thread, the network or something else), measured as it turns (`map.report()`): its frames, the GPU by layer, the servers, the causes of slowness with what to do',
  },
];
