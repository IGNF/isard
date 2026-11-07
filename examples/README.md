# Examples

Each folder is a page: `index.html` and its `main.ts`, importing `isard` as an application does. The default
basemap is OpenFreeMap's (OpenStreetMap data); the French examples take the IGN's data from the Géoplateforme (WFS of
BD TOPO and ADMIN EXPRESS, PLAN.IGN, orthophotos, WMS of the relief), the Moon's and Mars's come from NASA's Trek, no key
needed.

Each is also written in React, with components, in [`react/`](react/) (the same folder names); those the notebook
widget can draw (its layers, no overlays of the page) in Python, in [`python/`](python/) (`isard-map`, run by the
package's tests); as a React Native app in [`react-native/`](react-native/) (`isard-react-native`, run on React
Native for Web); and as a web component in [`element/`](element/) (`<isard-map>`, its simple options as attributes).

## Getting started

| Example | Shows |
|---|---|
| [A map](basic/main.ts) | the vector basemap, controls, a draggable marker and its popup |
| [The globe](globe/main.ts) | turning in its atmosphere, a flight to a click |
| [Globe IGN](globe-ign/main.ts) | orthophotos, relief, PLAN IGN's vector tiles kept as vectors, its labels, buildings; scale, minimap, search |
| [Stops on a line](react/stops/main.tsx) | React only: stops added by clicks, markers with their popups of JSX |

## Basemaps

| Example | Shows |
|---|---|
| [Vector basemaps](vector/main.ts) | OpenFreeMap's styles, a restyled subset, the water drawn as geometry |
| [The Moon](moon/main.ts) | another body: the LRO mosaic reprojected over LOLA's relief, the Apollo sites, its craters in 3D |
| [Mars](mars/main.ts) | a body with an atmosphere: its dusty halo, the Viking mosaic over MOLA's relief, Olympus Mons in 3D |

## Relief and rasters

| Example | Shows |
|---|---|
| [Relief and a ground shader](relief/main.ts) | your WGSL over the mountains |
| [A relief of several sources](relief-sources/main.ts) | the IGN's terrain model, France only, composed over the worldwide Terrain Tiles beyond the border at the Mont Blanc; a pit dug within a polygon |
| [Cloud-Optimized GeoTIFF](cog/main.ts) | the Mont Blanc from two Cloud-Optimized GeoTIFFs read by range requests: a Sentinel-2 image in UTM over the Copernicus DEM as relief, or its altitudes colored |
| [A map in time](time-series/main.ts) | the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to Disneyland Paris and Val d'Europe, a time control running the clock |
| [A raster within an area](raster-mask/main.ts) | the coastal chart of the SHOM and the IGN at sea, the orthophotos on land around Saint-Malo, the chart masked by the communes of the coast |

## Data layers

| Example | Shows |
|---|---|
| [GeoJSON layers](geojson/main.ts) | fills by value, outlines, labels, picking |
| [Lambert-93 data](lambert93/main.ts) | PLAN IGN reprojected from Lambert-93, a WFS in EPSG:2154, a GPX file |
| [Travel times on hover](network/main.ts) | a network recolored at every move |

## Services and access

| Example | Shows |
|---|---|
| [Find a building](find-building/main.ts) | the building at an address found in the BD TOPO, framed, its tiles of Bâtiments 3D loaded to their finest level and the building found and colored there |
| [OGC API - Features](ogc-features/main.ts) | the vineyards of Rhineland-Palatinate from an OGC API - Features service, a wine region's only (a CQL2 filter) |
| [OGC API - Tiles](ogc-tiles/main.ts) | a mosaic of images and its roads from OGC API - Tiles map and vector tilesets, read from their metadata |
| [Private sources](private-sources/main.ts) | a private stream of the Géoplateforme read with an account: its header on every request to the private streams (`setRequestHeaders`), the communes of the Métropole Nice Côte d’Azur colored by their forest |

## 3D city

| Example | Shows |
|---|---|
| [A 3D vector map](vector-3d/main.ts) | Paris from a MapLibre style all as geometry: streets, water, raised buildings, trees, labels |
| [Paris by night](vector-night/main.ts) | the 3D vector map once the sun has set: lit windows, glowing streets |
| [Trees](trees/main.ts) | the woods of the forest of Fontainebleau as 3D trees over the relief, scattered from the vector tiles |
| [An ortho on the city's roofs](ortho-city/main.ts) | the IGN's orthophotos draped on the roofs of a vector basemap's buildings around the Louvre |
| [Buildings](buildings/main.ts) | raised to their height, colored by it |

## 3D Tiles

| Example | Shows |
|---|---|
| [3D Tiles](tiles3d/main.ts) | the Lille photomesh, or a tileset of any URL (`?url=`), framed once read |
| [3D Tiles features](tiles3d-features/main.ts) | buildings picked with their properties, the layer tinted |
| [Bâtiments 3D](batiments-3d/main.ts) | the IGN's buildings of France in 3D (a beta) over the 3D vector map, picked with their BD TOPO attributes |
| [Bâtiments 3D by an attribute](batiments-3d-theme/main.ts) | the IGN's buildings in 3D colored by their use, height or age (a thematic map, `featureColor`), recolored at run time, steady as the tiles refine |
| [Gaussian splats](splats/main.ts) | a grain elevator captured as 2.8 million Gaussian splats in 3D Tiles (glTF KHR_gaussian_splatting, SPZ), each tile's splats blended back to front |
| [An ortho on the roofs](ortho-roofs/main.ts) | the IGN's orthophotos draped on the roofs of Bâtiments 3D around the Opéra, the Plan IGN on the ground |

## Point clouds

| Example | Shows |
|---|---|
| [Point clouds](pointcloud/main.ts) | Notre-Dame de Paris in the IGN's LiDAR HD, a COPC file read by range requests |
| [LiDAR HD over France](lidar-hd/main.ts) | the IGN's LiDAR HD over the whole of France, finer as you come down: one of its models shaded (the surface, the ground or the heights), then the points of the tiles around the center, opened as the camera moves |
| [A virtual point cloud](vpc/main.ts) | four tiles of LiDAR HD in the heart of Paris, four COPC files listed in a VPC and read as one |

## Models in the scene

| Example | Shows |
|---|---|
| [glTF models](models/main.ts) | wind turbines on the relief, textured trucks, picked |
| [A photo thrown onto the scene](projected-image/main.ts) | a photo of the Hôtel de Ville thrown onto the buildings from where it was taken, hidden where its camera does not see |
| [A video in the scene](video/main.ts) | a video thrown onto the Hôtel de Ville from the middle of its square, hidden where the projector does not see, and on a screen standing in it |
| [A drone's video](drone-video/main.ts) | a drone following a truck on a highway, its video thrown onto the ground from the camera of each frame as its KLV metadata (MISB ST 0601) says, the map following the frame |
| [Models along paths](model-paths/main.ts) | Cesium's milk trucks driving loops of a few blocks in the 8th arrondissement at about 30 km/h along OpenStreetMap's streets, and walkers round the Arc de Triomphe, their animations (wheels, steps) at the map's time; one followed by the camera |
| [Space Shuttle Discovery](smithsonian/main.ts) | the Smithsonian's scan (CC0, 150,000 triangles, 2048 px textures) at full size beside the hangar that keeps it, in the sun |
| [3D panels](panels/main.ts) | elements of the page standing in 3D, raised markers |
| [three.js in the map](threejs/main.ts) | a custom layer sharing the depth of the buildings |

## Street level

| Example | Shows |
|---|---|
| [Panoramas](panoramas/main.ts) | street-level images of Paris projected onto the buildings, a walk from one to the next |
| [Panoramax](panoramax/main.ts) | the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D, each standing where it was taken |
| [Panoramax 360°](panoramax-360/main.ts) | a walk in Panoramax's 360° photos along the Louvre, each projected onto the city around |

## BIM and indoor

| Example | Shows |
|---|---|
| [IFC models](ifc/main.ts) | two BIM models read from their IFC files (web-ifc): storey by storey as they are meshed, an element highlighted and its IFC properties shown on a click |
| [A georeferenced BIM scene](ifc-scene/main.ts) | buildingSMART's scene, one IFC file per discipline, each placed by its own IfcMapConversion: they fit together |
| [A section box](section-box/main.ts) | the KIT's FZK-Haus cut by a box, a cylinder or a prism on a polygon, inside it or outside it as in a BIM viewer, the walls' sections filled; its handles size and move it |
| [A BIM building](bim/main.ts) | a COLLADA model read into glTF in the page, set on the IGN's orthophotos and relief |
| [Inside a shopping mall](mall/main.ts) | Les 4 Temps at La Défense, its five floors stacked: shops, escalators, lifts, toilets, from OpenStreetMap's indoor data |

## Simulations

| Example | Shows |
|---|---|
| [Rising water](flood/main.ts) | the Seine rising through Paris over the IGN's terrain model, the floods of 2016 and 1910, the area under water |
| [Wind](wind/main.ts) | the wind over the whole world through a day (NOAA's GFS, read from its GRIB2 file) as particles it carries, a clock for the hour |
| [Wind over France](wind-france/main.ts) | Météo-France's AROME every 2.5 km (its GRIB2 file, CCSDS-packed), a clock through its hours |
| [Wind in the streets](wind-streets/main.ts) | the model's wind through the streets around the Louvre, round the buildings, at the hour of a clock |

## Measures and analyses

| Example | Shows |
|---|---|
| [Measure](measure/main.ts) | lengths in space between points clicked on the roofs of Bâtiments 3D and the relief, around the Tour Montparnasse |
| [Elevation profile](profile/main.ts) | the relief along a line from Chamonix to the Aiguille du Midi, its chart linked to the map |
| [Viewshed](viewshed/main.ts) | what can be seen from a point over the relief and the buildings (prototype) |
| [Lines of sight](line-of-sight/main.ts) | from the Aiguille du Midi, whether the valley, the summits and Courmayeur past the massif are seen: lines green up to what stands in the way, red past it |
| [A radar's coverage](coverage/main.ts) | from the Croix de Chamrousse, where an aircraft at an altitude over the valley of Grenoble is seen by a radar (green) or hidden by the relief (red) |
| [Viewshed on a mesh](viewshed-mesh/main.ts) | the same over the textured mesh of Strasbourg (3D Tiles) |

## Comparing two states

| Example | Shows |
|---|---|
| [Swipe](swipe/main.ts) | the orthophotos of 1950-1965 against today's, either side of a line |
| [Swipe on a mesh](swipe-mesh/main.ts) | the photomeshes of Strasbourg of 2018 and 2022, each on its side of the line |

## Mobile apps

| Example | Shows |
|---|---|
| [Places (React Native)](react-native/places/main.tsx) | places of Paris over the map in an app's WebView, the place tapped named in a native sheet, a button per place flying to it |
| [My location (React Native)](react-native/location/main.tsx) | the phone's position from `expo-location`, a dot within the circle of its accuracy, a button following it |

`bun run dev` at the root builds them and serves them on http://127.0.0.1:5180/examples/. They are also live in the
documentation, next to their code.
