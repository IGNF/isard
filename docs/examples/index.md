# Examples

Each example is a page of `examples/` in the repository: an
`index.html` and its `main.ts`, importing `isard` as an application does. Each one is also written
in React, with components (`examples/react/`): each page shows both sources, a tab for each. The basemap is
OpenFreeMap's (OpenStreetMap data); the French examples take the IGN's data from the Géoplateforme, the Moon's and
Mars's come from NASA, no key needed.

Each example's page says whether it needs another library than isard, and shows a small diagram of what it calls:
its script's functions, the modules and workers they load, the services its data comes from. Most need isard alone;
the [IFC examples](./ifc) download web-ifc when they run, [Space Shuttle Discovery](./smithsonian) Google's Draco decoder, and
[three.js](./threejs) bundles three.js with its script.

`?renderer=webgl2` in an example's address (its full page) draws its maps through the WebGL2 fallback, `?renderer=webgpu`
through WebGPU: the two compared where one misbehaves (a browser, a driver). The diagnostics page (`live/diagnostics/` on this site) shows what
a browser gives isard.

## Getting started

| | |
|---|---|
| [A map](./basic) | the vector basemap, controls, a draggable marker and its popup |
| [The globe](./globe) | turning in its atmosphere, a flight to a click |
| [Globe IGN](./globe-ign) | orthophotos, relief, PLAN IGN's vector tiles kept as vectors, its labels, buildings; scale, minimap, search |
| [Stops on a line](./stops) | React only: stops added by clicks, markers with their popups of JSX |
| [Camera controls](./camera-controls) | each gesture on or off, its speed; a free flight on the keyboard at street level |
| [Immersive views](./xr) | Paris in a headset at 1:1, or on a table at 1:2000 (WebXR) |

## Basemaps

| | |
|---|---|
| [Vector basemaps](./vector) | OpenFreeMap's styles, a restyled subset, the water drawn as geometry |
| [The Moon](./moon) | another body: the LRO mosaic reprojected over LOLA's relief, the Apollo sites, its craters in 3D |
| [Mars](./mars) | a body with an atmosphere: its dusty halo, the Viking mosaic over MOLA's relief, Olympus Mons in 3D |

## Relief and rasters

| | |
|---|---|
| [Relief and a ground shader](./relief) | your WGSL over the mountains |
| [A shader layer](./shader-layer) | columns instanced by your WGSL, solid and picked, on WebGPU and the WebGL2 fallback |
| [NITF images](./nitf) | Briançon in NITF files: a CADRG-like frame of PLAN IGN (vector quantization), or the ortho in JPEG blocks |
| [A GeoPackage](./geopackage) | Briançon in one file read in place: PLAN IGN in its Lambert-93 tile grid, reprojected, and the forts as features |
| [Tiles in MBTiles](./mbtiles) | Briançon carried in two MBTiles files read in place by range requests: PLAN IGN's images, OpenFreeMap's vector tiles |
| [Elevations from DTED](./dted) | the Mont Blanc's relief read from a DTED level 1 cell, over the Terrain Tiles beyond its degree |
| [A relief of several sources](./relief-sources) | the IGN's terrain model, France only, composed over the worldwide Terrain Tiles beyond the border at the Mont Blanc; a pit dug within a polygon |
| [Cloud-Optimized GeoTIFF](./cog) | the Mont Blanc from two Cloud-Optimized GeoTIFFs read by range requests: a Sentinel-2 image in UTM over the Copernicus DEM as relief, or its altitudes colored |
| [A map in time](./time-series) | the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to Disneyland Paris and Val d'Europe, a time control running the clock |
| [A raster within an area](./raster-mask) | the coastal chart of the SHOM and the IGN at sea, the orthophotos on land around Saint-Malo, the chart masked by the communes of the coast |

## Data layers

| | |
|---|---|
| [GeoJSON layers](./geojson) | fills by value, outlines, labels, picking |
| [A polar view](./polar) | Greenland flat in NSIDC's polar stereographic projection (EPSG:3413), its grid in kilometres |
| [Lambert-93 data](./lambert93) | PLAN IGN reprojected from Lambert-93, a WFS in EPSG:2154, a GPX file |
| [A tactical situation](./military) | units as their military symbols, a boundary, a phase line, axes of advance, an objective: codes in letters and in digits |
| [Airspace volumes](./airspace) | a control zone, a terminal area to FL 115, a restricted area and a corridor over Grenoble's relief; range rings; a flight tested against them |
| [Positions in MGRS](./mgrs) | the MGRS grid, the pointer's position in MGRS, one typed in the search box |
| [Overseas in UTM](./overseas) | Guadeloupe, Martinique, French Guiana, Réunion, Mayotte each drawn flat in its own UTM zone, as the IGN maps them |
| [A Shapefile](./shapefile) | the communes around Lyon from a zipped Shapefile in Lambert-93; drop your own |
| [Travel times on hover](./network) | a network recolored at every move |

## Services and access

| | |
|---|---|
| [Find a building](./find-building) | the building at an address found in the BD TOPO, framed, its tiles of Bâtiments 3D loaded to their finest level and the building found and colored there |
| [OGC API - Features](./ogc-features) | the vineyards of Rhineland-Palatinate from an OGC API - Features service, a wine region's only (a CQL2 filter) |
| [OGC API - Tiles](./ogc-tiles) | a mosaic of images and its roads from OGC API - Tiles map and vector tilesets, read from their metadata |
| [Vector tiles in another grid](./ogc-grid) | the Moselle's vineyards from an OGC API - Tiles tileset in UTM zone 32N, redrawn as Web Mercator tiles |
| [Private sources](./private-sources) | a private stream of the Géoplateforme read with an account: its header on every request to the private streams (`setRequestHeaders`), the communes of the Métropole Nice Côte d’Azur colored by their forest |
| [A closed network](./closed-network) | the map's requests kept on the network's servers (`setAllowedOrigins`), PLAN IGN from a folder gathered by `isard-assets`, OpenStreetMap's tiles refused |

## 3D city

| | |
|---|---|
| [A 3D vector map](./vector-3d) | Paris from a MapLibre style all as geometry: streets, water, raised buildings, trees, labels |
| [Paris by night](./vector-night) | the 3D vector map once the sun has set: lit windows, glowing streets |
| [Trees](./trees) | the woods of the forest of Fontainebleau as 3D trees over the relief, scattered from the vector tiles |
| [An ortho on the city's roofs](./ortho-city) | the IGN's orthophotos draped on the roofs of a vector basemap's buildings around the Louvre |
| [Buildings](./buildings) | raised to their height, colored by it |

## 3D Tiles

| | |
|---|---|
| [3D Tiles](./tiles3d) | the Lille photomesh, or a tileset of any URL (`?url=`), framed once read |
| [3D Tiles features](./tiles3d-features) | buildings picked with their properties, the layer tinted |
| [Bâtiments 3D](./batiments-3d) | the IGN's buildings of France in 3D (a beta) over the 3D vector map, picked with their BD TOPO attributes |
| [Bâtiments 3D by an attribute](./batiments-3d-theme) | the IGN's buildings in 3D colored by their use, height or age (a thematic map, `featureColor`), recolored at run time, steady as the tiles refine |
| [Gaussian splats](./splats) | a grain elevator captured as 2.8 million Gaussian splats in 3D Tiles (glTF KHR_gaussian_splatting, SPZ), each tile's splats blended back to front |
| [A square of Paris in splats](./splats-paris) | 10 million Gaussian splats cut into 3D Tiles with levels of detail by `splats:tiles`, the detail the view needs drawn only |
| [An ortho on the roofs](./ortho-roofs) | the IGN's orthophotos draped on the roofs of Bâtiments 3D around the Opéra, the Plan IGN on the ground |

## Point clouds

| | |
|---|---|
| [Point clouds](./pointcloud) | Notre-Dame de Paris in the IGN's LiDAR HD, a COPC file read by range requests |
| [LiDAR HD over France](./lidar-hd) | the IGN's LiDAR HD over the whole of France, finer as you come down: one of its models shaded (the surface, the ground or the heights), then the points of the tiles around the center, opened as the camera moves |
| [A virtual point cloud](./vpc) | four tiles of LiDAR HD in the heart of Paris, four COPC files listed in a VPC and read as one |

## Models in the scene

| | |
|---|---|
| [glTF models](./models) | wind turbines on the relief, textured trucks, picked |
| [A photo thrown onto the scene](./projected-image) | a photo of the Hôtel de Ville thrown onto the buildings from where it was taken, hidden where its camera does not see |
| [A video in the scene](./video) | a video thrown onto the Hôtel de Ville from the middle of its square, hidden where the projector does not see, and on a screen standing in it |
| [A drone's video](./drone-video) | a drone following a truck on a highway, its video thrown onto the ground from the camera of each frame as its KLV metadata (MISB ST 0601) says, the map following the frame |
| [Models along paths](./model-paths) | Cesium's milk trucks driving loops of a few blocks in the 8th arrondissement at about 30 km/h, along OpenStreetMap's streets (one-way streets kept), at the map's time; one followed by the camera |
| [Space Shuttle Discovery](./smithsonian) | the Smithsonian's scan (CC0, 150,000 triangles, 2048 px textures) at full size beside the hangar that keeps it, in the sun |
| [3D panels](./panels) | elements of the page standing in 3D, raised markers |
| [three.js in the map](./threejs) | a custom layer sharing the depth of the buildings |

## Street level

| | |
|---|---|
| [Panoramas](./panoramas) | street-level images of Paris projected onto the buildings, a walk from one to the next |
| [Panoramax](./panoramax) | the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D, each standing where it was taken |
| [Panoramax 360°](./panoramax-360) | a walk in Panoramax's 360° photos along the Louvre, each projected onto the city around |

## BIM and indoor

| | |
|---|---|
| [IFC models](./ifc) | two BIM models read from their IFC files (web-ifc): storey by storey as they are meshed, an element highlighted and its IFC properties shown on a click |
| [A georeferenced BIM scene](./ifc-scene) | buildingSMART's scene, one IFC file per discipline, each placed by its own IfcMapConversion: they fit together |
| [A section box](./section-box) | the KIT's FZK-Haus cut by a box, a cylinder or a prism on a polygon, inside it or outside it as in a BIM viewer, the walls' sections filled; its handles size and move it |
| [A BIM building](./bim) | a COLLADA model read into glTF in the page, set on the IGN's orthophotos and relief |
| [Inside a shopping mall](./mall) | Les 4 Temps at La Défense, its five floors stacked: shops, escalators, lifts, toilets, from OpenStreetMap's indoor data |

## Simulations

| | |
|---|---|
| [Rising water](./flood) | the Seine rising through Paris over the IGN's terrain model, the floods of 2016 and 1910, the area under water |
| [Wind](./wind) | the wind over the whole world through a day (NOAA's GFS, read from its GRIB2 file) as particles it carries, a clock for the hour |
| [Wind over France](./wind-france) | Météo-France's AROME every 2.5 km (its GRIB2 file, CCSDS-packed), a clock through its hours |
| [Wind in the streets](./wind-streets) | the model's wind through the streets around the Louvre, round the buildings, at the hour of a clock |

## Measures and analyses

| | |
|---|---|
| [Measure](./measure) | lengths in space between points clicked on the roofs of Bâtiments 3D and the relief, around the Tour Montparnasse |
| [Elevation profile](./profile) | the relief along a line from Chamonix to the Aiguille du Midi, its chart linked to the map |
| [Viewshed](./viewshed) | what can be seen from a point over the relief and the buildings (prototype) |
| [Lines of sight](./line-of-sight) | from the Aiguille du Midi, whether the valley, the summits and Courmayeur past the massif are seen: lines green up to what stands in the way, red past it |
| [A radar's coverage](./coverage) | from the Croix de Chamrousse, where an aircraft at an altitude over the valley of Grenoble is seen by a radar (green) or hidden by the relief (red); the volume it covers in space |
| [Viewshed on a mesh](./viewshed-mesh) | the same over the textured mesh of Strasbourg (3D Tiles) |

## Comparing two states

| | |
|---|---|
| [Swipe](./swipe) | the orthophotos of 1950-1965 against today's, either side of a line |
| [Swipe on a mesh](./swipe-mesh) | the photomeshes of Strasbourg of 2018 and 2022, each on its side of the line |
| [Effects over the frame](./effects) | the application's passes in WGSL: the buildings outlined from the depth, a grading |

## Performance

| | |
|---|---|
| [Performance report](./perf-report) | what holds a map back (the GPU, the main thread, the network or something else), measured as it turns (`map.report()`): its frames, the GPU by layer, the servers, the causes of slowness with what to do |

## Mobile apps

| | |
|---|---|
| [Places (React Native)](../mobile/react-native/) | places of Paris over the map in an app's WebView, the place tapped named in a native sheet, a button per place flying to it |
| [My location (React Native)](../mobile/react-native/location) | the phone's position from `expo-location`, a dot within the circle of its accuracy, a button following it |
