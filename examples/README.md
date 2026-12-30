# Examples

Each folder is a page: `index.html` and its `main.ts`, importing `isard` as an application does. The default
basemap is OpenFreeMap's (OpenStreetMap data); the French examples take the IGN's data from the Géoplateforme (WFS of
BD TOPO and ADMIN EXPRESS, PLAN.IGN, orthophotos, WMS of the relief), the Moon's and Mars's come from NASA's Trek, no key
needed.

Each is also written in React, with components, in [`react/`](react/) (the same folder names); those the notebook
widget can draw (its layers, no overlays of the page) in Python, in [`python/`](python/) (`isard-map`, run by the
package's tests); and as a web component in [`element/`](element/) (`<isard-map>`, its simple options as attributes). Some of these
versions do less than the TypeScript one (fewer switches, one file instead of two, no form): start from `main.ts` to
see all an example does.

In Python, `m.add_circles`, `m.add_lines`, `m.add_fills`, `m.add_extrusions`, `m.add_symbols`,
`m.add_volumes`, `m.add_tiles3d` and `m.add("raster", …)`,
which takes the kind by its name, add a layer kept by its id (`set_data`, replaced when added again). The map's other
methods (`m.add_raster(…)`, `m.add_models(…)`…) and `m.js.add_…(…)` answer the layer as an object to pass on or to call
(`set_style`, a swipe), in the order of the other calls.

The sample files the examples read are in a repository apart, [isard-data](https://github.com/graffkevin/isard-data), served by
jsDelivr at a tag: a new file is a commit and a new tag there, the example naming that tag.

[Diagnostics](diagnostics/main.ts) is a tool, not an example to start from: a page that reports what a browser gives
isard and how the map draws there, to join to an issue.

## Getting started

| Example | Shows |
|---|---|
| [A map](basic/main.ts) | The vector basemap, controls, a draggable marker and its popup |
| [The globe](globe/main.ts) | Turning in its atmosphere, a flight to a click |
| [Globe IGN](globe-ign/main.ts) | Orthophotos, relief, PLAN IGN's vector tiles kept as vectors, its labels, buildings; scale, minimap, search |
| [Stops on a line](react/stops/main.tsx) | React only: stops added by clicks, markers with their popups of JSX |
| [Camera controls](camera-controls/main.ts) | Each gesture on or off, its speed; a free flight on the keyboard at street level |
| [A map in JSON](map-description/main.ts) | The whole map in one JSON file: its layers by URL and expressions, its controls; setSpec and toSpec |
| [Immersive views](xr/main.ts) | Paris in a headset at 1:1, or on a table at 1:2000 (WebXR) |

## Basemaps

| Example | Shows |
|---|---|
| [Vector basemaps](vector/main.ts) | OpenFreeMap's styles, a restyled subset, the water drawn as geometry |
| [The Moon](moon/main.ts) | Another body: the LRO mosaic reprojected over LOLA's relief, the Apollo sites, its craters in 3D |
| [Mars](mars/main.ts) | A body with an atmosphere: its dusty halo, the Viking mosaic over MOLA's relief, Olympus Mons in 3D |

## Relief and rasters

| Example | Shows |
|---|---|
| [Relief and a ground shader](relief/main.ts) | Your WGSL over the mountains |
| [A shader layer](shader-layer/main.ts) | Columns instanced by your WGSL, solid and picked |
| [A relief of several sources](relief-sources/main.ts) | The IGN's terrain model, France only, composed over the worldwide Terrain Tiles beyond the border at the Mont Blanc; a pit dug within a polygon |
| [Elevations from DTED](dted/main.ts) | The Mont Blanc's relief read from a DTED level 1 cell, over the Terrain Tiles beyond its degree |
| [Tiles in MBTiles](mbtiles/main.ts) | Briançon carried in two MBTiles files read in place by range requests: PLAN IGN's images, OpenFreeMap's vector tiles |
| [A GeoPackage](geopackage/main.ts) | Briançon in one file read in place: PLAN IGN in its Lambert-93 tile grid, reprojected, and the forts as features |
| [NITF images](nitf/main.ts) | Briançon in NITF files: a CADRG-like frame of PLAN IGN (vector quantization), or the ortho in JPEG blocks |
| [Cloud-Optimized GeoTIFF](cog/main.ts) | The Mont Blanc from two Cloud-Optimized GeoTIFFs read by range requests: a Sentinel-2 image in UTM over the Copernicus DEM as relief, or its altitudes colored |
| [A raster within an area](raster-mask/main.ts) | The coastal chart of the SHOM and the IGN at sea, the orthophotos on land around Saint-Malo, the chart masked by the communes of the coast |
| [A map in time](time-series/main.ts) | The IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to Disneyland Paris and Val d'Europe, a time control running the clock |

## Data layers

| Example | Shows |
|---|---|
| [GeoJSON layers](geojson/main.ts) | Fills by value, outlines, labels, picking |
| [Lambert-93 data](lambert93/main.ts) | PLAN IGN reprojected from Lambert-93, a WFS in EPSG:2154, a GPX file |
| [A polar view](polar/main.ts) | Greenland flat in NSIDC's polar stereographic projection (EPSG:3413), its grid in kilometres |
| [Positions in MGRS](mgrs/main.ts) | The MGRS grid, the pointer's position in MGRS, one typed in the search box |
| [Airspace volumes](airspace/main.ts) | A control zone, a terminal area to FL 115, a restricted area and a corridor over Grenoble's relief; range rings; a flight tested against them |
| [A tactical situation](military/main.ts) | Units as their military symbols, a boundary, a phase line, axes of advance, an objective: codes in letters and in digits |
| [Overseas in UTM](overseas/main.ts) | Guadeloupe, Martinique, French Guiana, Réunion, Mayotte each drawn flat in its own UTM zone, as the IGN maps them |
| [A Shapefile](shapefile/main.ts) | The communes around Lyon from a zipped Shapefile in Lambert-93; drop your own |
| [Travel times on hover](network/main.ts) | A network recolored at every move |

## Services and access

| Example | Shows |
|---|---|
| [Find a building](find-building/main.ts) | The building at an address found in the BD TOPO, framed, its tiles of Bâtiments 3D loaded to their finest level and the building found and colored there |
| [OGC API - Features](ogc-features/main.ts) | The municipalities of a district of North Rhine-Westphalia from an OGC API - Features service, the district's only (a CQL2 filter) |
| [OGC API - Tiles](ogc-tiles/main.ts) | A mosaic of images and its roads from OGC API - Tiles map and vector tilesets, read from their metadata |
| [Vector tiles in another grid](ogc-grid/main.ts) | Cologne's land use from an OGC API - Tiles tileset in UTM zone 32N, redrawn as Web Mercator tiles |
| [Private sources](private-sources/main.ts) | A private stream of the Géoplateforme read with an account: its header on every request to the private streams (`setRequestHeaders`), the communes of the Métropole Nice Côte d’Azur colored by their forest |
| [A closed network](closed-network/main.ts) | The map's requests kept on the network's servers (`setAllowedOrigins`), PLAN IGN from a folder gathered by `isard assets`, OpenStreetMap's tiles refused |

## 3D city

| Example | Shows |
|---|---|
| [A 3D vector map](vector-3d/main.ts) | Paris from a MapLibre style all as geometry: streets, water, raised buildings, trees, labels |
| [Paris by night](vector-night/main.ts) | The 3D vector map once the sun has set: lit windows, glowing streets |
| [Trees](trees/main.ts) | The woods of the forest of Fontainebleau as 3D trees over the relief, scattered from the vector tiles |
| [An ortho on the city's roofs](ortho-city/main.ts) | The IGN's orthophotos draped on the roofs of a vector basemap's buildings around the Louvre |
| [Buildings](buildings/main.ts) | Raised to their height, colored by it |
| [A WFS followed](wfs-tiles/main.ts) | The BD TOPO's buildings asked for tile by tile as the view moves |

## 3D Tiles

| Example | Shows |
|---|---|
| [3D Tiles](tiles3d/main.ts) | The Lille photomesh, or a tileset of any URL (`?url=`), framed once read |
| [3D Tiles features](tiles3d-features/main.ts) | Buildings picked with their properties, the layer tinted |
| [3D Tiles in Draco](tiles3d-draco/main.ts) | 232 small tiles of the Lille photomesh around the Grand Place, their geometry compressed with Draco |
| [Bâtiments 3D](batiments-3d/main.ts) | The IGN's buildings of France in 3D (a beta) over the 3D vector map, picked with their BD TOPO attributes |
| [Bâtiments 3D by an attribute](batiments-3d-theme/main.ts) | The IGN's buildings in 3D colored by their use, height or age (a thematic map, `featureColor`), recolored at run time, steady as the tiles refine |
| [An ortho on the roofs](ortho-roofs/main.ts) | The IGN's orthophotos draped on the roofs of Bâtiments 3D around the Opéra, the Plan IGN on the ground |
| [Gaussian splats](splats/main.ts) | A grain elevator captured as 2.8 million Gaussian splats in 3D Tiles (glTF KHR_gaussian_splatting, SPZ), each tile's splats blended back to front |
| [A square of Paris in splats](splats-paris/main.ts) | 10 million Gaussian splats cut into 3D Tiles with levels of detail by `splats:tiles`, the detail the view needs drawn only |

## Point clouds

| Example | Shows |
|---|---|
| [Point clouds](pointcloud/main.ts) | Notre-Dame de Paris in the IGN's LiDAR HD, a COPC file read by range requests |
| [An EPT point cloud](pointcloud-ept/main.ts) | The USGS's LiDAR of Los Angeles, an Entwine Point Tile read by its ept.json |
| [A Potree point cloud](pointcloud-potree/main.ts) | iTowns' sample lion, a Potree 2.0 octree compressed by Brotli |
| [LiDAR HD over France](lidar-hd/main.ts) | The IGN's LiDAR HD over the whole of France, finer as you come down: one of its models shaded (the surface, the ground or the heights), then the points of the tiles around the center, opened as the camera moves |
| [A virtual point cloud](vpc/main.ts) | Four tiles of LiDAR HD in the heart of Paris, four COPC files listed in a VPC and read as one |

## Models in the scene

| Example | Shows |
|---|---|
| [glTF models](models/main.ts) | Wind turbines on the relief, vans, a morphing cube, picked |
| [Models along paths](model-paths/main.ts) | A thousand vans driving loops of a few blocks in the 8th arrondissement at about 30 km/h, along OpenStreetMap's streets (one-way streets kept), walkers round the Arc de Triomphe, at the map's time; a van followed by the camera |
| [A photo thrown onto the scene](projected-image/main.ts) | A photo of the Hôtel de Ville thrown onto the buildings from where it was taken, hidden where its camera does not see |
| [A video in the scene](video/main.ts) | A video thrown onto the Hôtel de Ville from the middle of its square, hidden where the projector does not see, and on a screen standing in it |
| [A drone's video](drone-video/main.ts) | A drone following a truck on a highway, its video thrown onto the ground from the camera of each frame as its KLV metadata (MISB ST 0601) says, the map following the frame |
| [Space Shuttle Discovery](smithsonian/main.ts) | The Smithsonian's scan (CC0, 150,000 triangles, 2048 px textures) at full size beside the hangar that keeps it, in the sun |
| [3D panels](panels/main.ts) | Elements of the page standing in 3D, raised markers |
| [three.js in the map](threejs/main.ts) | A custom layer sharing the depth of the buildings |

## Street level

| Example | Shows |
|---|---|
| [Panoramas](panoramas/main.ts) | Street-level images of Paris projected onto the buildings, a walk from one to the next |
| [Panoramax](panoramax/main.ts) | The open street-level photos of the IGN and OpenStreetMap France over Paris in 3D, each standing where it was taken |
| [Panoramax 360°](panoramax-360/main.ts) | A walk in Panoramax's 360° photos along the Louvre, each projected onto the city around |

## BIM and indoor

| Example | Shows |
|---|---|
| [IFC models](ifc/main.ts) | Two BIM models read from their IFC files (web-ifc): the storeys shown up to one, an element highlighted and its IFC properties shown on a click |
| [A georeferenced BIM scene](ifc-scene/main.ts) | buildingSMART's scene, one IFC file per discipline, each placed by its own IfcMapConversion: they fit together |
| [A section box](section-box/main.ts) | The KIT's FZK-Haus cut by a box, a cylinder or a prism on a polygon, inside it or outside it as in a BIM viewer, the walls' sections filled; its handles size and move it |
| [A BIM building](bim/main.ts) | A COLLADA model read by the models layer, set on the IGN's orthophotos and relief |
| [Inside a shopping mall](mall/main.ts) | Les 4 Temps at La Défense, its five floors stacked: shops, escalators, lifts, toilets, from OpenStreetMap's indoor data |

## Simulations

| Example | Shows |
|---|---|
| [Rising water](flood/main.ts) | The Seine rising through Paris over the IGN's terrain model, the floods of 2016 and 1910, the area under water |
| [Wind](wind/main.ts) | The wind over the whole world through a day (NOAA's GFS, read from its GRIB2 file) as particles it carries, a clock for the hour |
| [Wind over France](wind-france/main.ts) | Météo-France's AROME every 2.5 km (its GRIB2 file, CCSDS-packed), a clock through its hours |
| [Wind in the streets](wind-streets/main.ts) | The model's wind through the streets around the Louvre, round the buildings, at the hour of a clock |

## Measures and analyses

| Example | Shows |
|---|---|
| [Measure](measure/main.ts) | Lengths in space between points clicked on the roofs of Bâtiments 3D and the relief, around the Tour Montparnasse |
| [Elevation profile](profile/main.ts) | The relief along a line from Chamonix to the Aiguille du Midi, its chart linked to the map |
| [Viewshed](viewshed/main.ts) | What can be seen from a point over the relief and the buildings (prototype) |
| [Viewshed on a mesh](viewshed-mesh/main.ts) | The same over the textured mesh of Strasbourg (3D Tiles) |
| [Lines of sight](line-of-sight/main.ts) | From the Aiguille du Midi, whether the valley, the summits and Courmayeur past the massif are seen: lines green up to what stands in the way, red past it |
| [A radar's coverage](coverage/main.ts) | From the Croix de Chamrousse, where an aircraft at an altitude over the valley of Grenoble is seen by a radar (green) or hidden by the relief (red); the volume it covers in space |

## Comparing two states

| Example | Shows |
|---|---|
| [Swipe](swipe/main.ts) | The orthophotos of 1950-1965 against today's, either side of a line |
| [Swipe on a mesh](swipe-mesh/main.ts) | The photomeshes of Strasbourg of 2018 and 2022, each on its side of the line |
| [Effects over the frame](effects/main.ts) | The application's passes in WGSL: the buildings outlined from the depth, a grading |

## Performance

| Example | Shows |
|---|---|
| [Performance report](perf-report/main.ts) | What holds a map back (the GPU, the main thread, the network or something else), measured as it turns (`map.report()`): its frames, the GPU by layer, the servers, the causes of slowness with what to do |

`bun run dev` at the root builds them and serves them on http://127.0.0.1:5180/examples/. They are also live in the
documentation, next to their code.
