# Changelog

Every notable change of `isard`. The format follows [Keep a Changelog](https://keepachangelog.com), the
versions [Semantic Versioning](https://semver.org) (before 1.0.0, a minor version may change an API).

## [Unreleased]

### Breaking changes

- A striped GeoTIFF whose overviews are tiled (`gdaladdo` on GDAL's default file) is refused with an error. It was
  drawn from its first overview, at half its resolution, without a word. Make it a COG: `gdal_translate -of COG in.tif
  out.tif`.
- Credits (`attribution`, `customAttribution`, a server's) keep the elements MapLibre allows: links, images and simple
  text styles. Scripts, event handlers, `style` attributes and `data:` images are dropped.
- `ground_offset`, `in_triangle` and `BLEND_STEPS` are no longer declared before a custom layer's WGSL: a shader that
  uses them writes them.
- **The widgets are in `isard/ui`**, in the same npm package: `NavigationControl`, `ScaleControl`, `SearchControl`,
  `CoordinatesControl`, `MinimapControl`, `TimeControl`, `Marker`, `Popup`, `Panel`, `typedCoordinates`, `controlOf` and
  their types are imported from `isard/ui`, no longer from `isard`; the React components `Marker`, `Popup` and `Panel`,
  their `…Props` and `…Handle` types from `isard/ui/react`, no longer from `isard/react`. `AttributionControl`, the `Control` interface and
  `isard/react`'s `Control` do not move, nor do the `controls` option, `<isard-map>` and Python: a map described with
  controls loads `isard/ui` by itself. `map.setSpec` places the first ones once it is loaded, its
  layers not waiting for it.

- Python: `m.add(kind, handle, id='…')`, with data the page holds, raises `ValueError`: the id was ignored. Keep the
  layer returned.

- The style's expressions, where MapLibre raises an error on a value of another type, no longer convert it: a condition
  (a filter, `case`, `!`, `all`, `any`) that is a number or a text holds for nothing, `upcase` and `downcase` take a
  text only, `rgb` and `rgba` out of range give the property's default. Write `["to-boolean", ["get", "oneway"]]` or
  `["==", ["get", "oneway"], 1]`.

- `atmosphere`: `fogGroundBlend` now goes the way MapLibre's does: where the ground's fog starts, from the eye (0) to
  the far plane (1, no fog); it was the other way round. A map that sets it writes `1 - fogGroundBlend`; one that does
  not looks the same (default 0.6, for 0.4 before).

- **WebGPU only.** The WebGL2 fallback is gone: where a browser or a WebView gives no WebGPU, `GeoMap.create` rejects
  with `isard: WebGPU is not available…` (the browser's error as its `cause`), before the engine is downloaded. Gone
  with it: `isard_webgl2_bg.wasm`, the options `renderer` and `webgl2WasmUrl`, `GeoMap.renderer`, `MapReport.renderer`
  and its `webgl2` cause, the `recovery` field of `gpulost`, the immersive sessions on `XRWebGLLayer`
  (`GeoMap.xrSupported(mode)` is false where the browser does not bind WebXR to WebGPU). The QGIS plugin opens the
  viewer in the web browser where its panel has no WebGPU.

- **`isard-react-native` is no longer made.** Its versions on npm stay there; an app shows a map as `apps/mobile` does,
  isard's page in a `react-native-webview` WebView.

- **The files served with the package.** `basemap.worker.js` is gone, with the options `basemapWorkerUrl` (Python's
  `basemap_worker_url`) and `VectorTilesOptions.workerUrl`: `workerUrl` names the one worker, `decoder.worker.js`.
  `isard_tess_bg.wasm` is `isard_vector_tiles_bg.wasm` (`tessWasmUrl` is `vectorTilesWasmUrl`), `isard_basis_bg.wasm` is
  `isard_ktx2_bg.wasm`. New files, each downloaded when first needed: `decoder.page.js` (a map without workers),
  `isard_archives_bg.wasm` (PMTiles, MBTiles, GeoPackage), `isard_collada_bg.wasm`, `isard_ifc_bg.wasm`,
  `isard_nitf_bg.wasm`, `isard_regrid_bg.wasm` (vector tiles of another grid), `isard_coordinate_grids_bg.wasm`,
  `isard_services_bg.wasm` and `isard_report_bg.wasm` (`map.report()`). A page serving the files itself serves the whole
  folder; `isard/vite` copies them.

- **Altitudes above the sea are above the geoid**, where the relief is raised by it (`terrain: 'ign'`, or `geoid:
  true`). `altitudeReference: 'sea'` of models, clipping volumes, projected images, videos and lines, `floorReference`
  and `ceilingReference: 'sea'` of volumes (their default) and a viewshed's `altitude` were metres above the ellipsoid:
  what they place now stands 44 to 50 m higher in mainland France, on the relief's own altitudes. Remove a correction
  made by hand, or say that the height is above the ellipsoid (a GNSS height); from a viewshed's `altitude`, subtract
  `map.geoidHeight(lonLat)`:

  ```ts
  // Before: the geoid added by the application
  map.addModels({ url, altitudeReference: 'sea', instances: [{ lonLat, altitude: ngf + map.geoidHeight(lonLat) }] });
  // Now
  map.addModels({ url, altitudeReference: 'sea', instances: [{ lonLat, altitude: ngf }] });
  map.addModels({ url, altitudeReference: 'ellipsoid', instances: [{ lonLat, altitude: gnss }] });
  ```

- **Altitudes in Corsica** are raised by the island's own geoid grid (the IGN's RAC23, to NGF-IGN78) instead of the edge
  of the mainland's: they stood 0.9 to 3.7 m too low. Files prepared there by `isard heights` no longer agree with the
  relief, and nothing says so when they are loaded: make them again from the original files (a converted one would be
  corrected twice).

- **GeoPackage: a feature's properties have their columns' names as the file writes them**, as in QGIS and GDAL. Up to
  2.38.1 they were in lower case and cut at the first space. A style, a filter, a label or a popup reading the former
  name finds nothing, without an error. Write the name the file has:

  ```ts
  const towns = await openGeoPackage('https://…/towns.gpkg').features('towns'); // columns NOM, "Nom commune", hauteur

  map.addSymbols({ data: towns, text: (p) => p.nom }); // before: NOM or "Nom commune", the last of the two
  map.addSymbols({ data: towns, text: (p) => p.NOM }); // now; in a style ['get', 'Nom commune']
  ```

  Names already in lower case and without a space (`hauteur`) do not change.

- **CSV: a column has one type.** It holds numbers when every filled cell reads as one (an empty cell is then null, no
  longer an empty text), else texts. Each cell had its own type: in a file of the communes, `75056` was a number beside
  the texts `01001` and `2A004`. One such code now makes the whole column text, and a comparison with a number finds
  nothing. Compare with a text:

  ```ts
  map.addCircles({ data: { url, format: 'csv' }, filter: ['==', ['get', 'code'], 75056] }); // before
  map.addCircles({ data: { url, format: 'csv' }, filter: ['==', ['get', 'code'], '75056'] }); // now
  ```

  In a function, `code == 75056` becomes `code == "75056"`.

- **`getBounds()` goes past ±180° across the antimeridian**: `[170, -10, 190, 10]`, where the box was cut at 180. With a
  pole in view it gives every longitude. Before comparing with a longitude or asking a service, bring one back with
  `((lon + 540) % 360) - 180`, or ask for the two boxes on each side of 180°.

- **CRSs read from a file.**
  - `crsOfWkt(wkt)` reads longitude first whatever the axes say; it honoured a geographic CRS's latitude-first axes.
    Write `crsOfWkt(wkt, { axisOrder: true })` for positions written latitude first. A Shapefile's `.prj` is still read
    with its axes.
  - A `.prj` (or a GeoPackage's CRS) is refused when its datum is not WGS 84's or one close to it (NTF, ED50, OSGB36,
    Tokyo, Belge 1972, GGRS87, Israel 1993, Vietnam 2000…), or put in place by a grid file (`PARAMETERFILE`,
    `PROJ4_GRIDS`), whether latitude or longitude first, or when its unit is not the metre: `crsOfWkt` gives undefined
    and the layer an error, where the file was drawn metres to hundreds of metres off. Name the CRS yourself, then give
    it: `registerCrs('EPSG:27572', proj4('EPSG:27572'))` and `crs: 'EPSG:27572'`.
  - A GeoArrow or GeoParquet geometry column whose CRS has no code (PROJJSON without `id`) is an error, unless it
    is in degrees on WGS 84, ETRS89 or RGF93: its positions were read as degrees whatever it was. Give the CRS its `id`
    (`EPSG:2154`) in the column's metadata, or convert the positions; a column without any CRS is still in
    longitudes and latitudes.

- **Files refused**, with an error saying why, where they were drawn wrongly or in part:
  - a GeoTIFF or COG in CMYK, YCbCr or Lab whose tiles are not JPEG or WebP images, of 16-bit floats or 64-bit integers,
    or with a palette but no color map: convert it to RGB (`rio convert --rgb`, `gdal_translate -of COG`);
  - a KTX2 texture of several layers or faces, a CADRG or CIB frame without its location section, a NITF file of a
    version other than 2.0, 2.1 and NSIF 1.0, or whose images are all in a compression not read (JPEG 2000, `C8`);
  - a NetCDF file whose axes are not evenly spaced or whose variables are laid out longitude first;
  - a damaged SQLite file (MBTiles, GeoPackage); more than 256 MB for a COG's tile, a database's value, a Draco stream,
    an instanced tile or a glTF's compressed views and images;
  - an object that is not GeoJSON (a server's `{ "error": … }`), which gave an empty layer.

- **Values refused instead of ignored or repaired**, with an `Error` whose message begins with `isard:`; the setting is
  not kept:
  - `body`: a radius that is not over 0, a flattening out of 0 to 1, a `relief` that does not hold 0 between its two
    heights, a color that is not a CSS color; `atmosphere`: a color that is not one (drawn black before);
  - `setClipVolume`: a volume without its shape or sizes, a polygon of fewer than 3 or more than 16 vertices (cut at 16
    before: simplify it);
  - `ogcFeatures`: a `bbox` that is not `[west, south, east, north]` (six numbers were sent as they were: leave the
    heights out);
  - networks: node values, edge costs, edge widths or line starts of a wrong length (cut, or the former ones kept,
    before);
  - a tactical graphic's control point without its latitude, splats without a longitude and a latitude, a CRS grid's
    `spacing` that is not over 0;
  - `addRaster`: `loader` with `grid: 'equirectangular'` (the loader was never called: give Web Mercator tiles without
    `grid`, or a `url`).

- **What an application's function throws is thrown to it.** `easeTo`, `flyTo` and `fitBounds` throw what `easing`
  throws, or when it gives no number; they call it for the whole move before it starts, no longer at each frame.
  `Tiles3dLayer.find` throws what its function throws. Catch it around the call.

- **`windFields` throws** when an east component has several north ones, none with its name, where it took the first. It
  no longer mixes the members of an ensemble, two regions, or the wind at 10 m and 100 m. Say which with `{ u, v, level,
  member }`.

- **`setRequestHeaders` compares whole hosts.** A prefix without its slash (`'https://data.example.org'`) is that host
  alone, and a relative one (`'/private/'`) the page's own; `'https://tiles.'` no longer matches every host beginning
  so. Call it once per host.

- **WMS 1.3.0 in EPSG:4326, 4258 or 4171**: `{bbox}` is written latitude first, as the standard says; it was longitude
  first. For a server that expects longitudes first, write `CRS=CRS:84` or `VERSION=1.1.1` in the URL.

- **The WGSL of an effect, a ground layer or a shader layer** can no longer declare a name the engine declares before it
  (`latitude`, `section`, `clipped`…, listed in the guide of custom layers): only those prefixed `isard_`
  were reserved. The error names it; rename it in your code.

- **Vector tiles.**
  - `VectorTiles.raster()`, `VectorRasterOptions`, React's `<Raster>` and the option `basemapTileSize` are gone:
    `tiles.vectors()` is drawn into the ground at every quality. Use `tiles.vectors({ layers, extraLayers })`
    (`<Geometry>`), its `opacity`, and its style layers' `minzoom` and `maxzoom`.
  - `VectorTiles.extrusions()`, `VectorExtrusionOptions` and React's `<Extrusions>` of vector tiles are gone: the
    buildings are a `fill-extrusion` layer of `vectors()`, the style's or one of `extraLayers`.
  - The vector basemaps, and the vector archives of `addPmtiles` and `addMbtiles`, are a `VectorLayer`, no longer a
    `RasterLayer`: no `saturation` nor mask, and they cannot be the raster of a `Drape` or of a `RasterMask`. An
    archive's `fill-extrusion` layers are raised.
  - `layer.layers` is `layer.getStyle().layers`, `layer.tileKeys` is `layer.getTileKeys()`, `layer.buildings3d` is
    `layer.getBuildings3d()`; `map.addVectorLayer` and `VectorSublayer` are gone. A value given to `setPaintProperty` or
    `setLayoutProperty` is typed `Json` (`null` takes a property back to its default). `isStreet` needs a map to have
    loaded the engine.
  - `labels()` has no `maxTiles` any more and returns a layer without features. `new VectorTiles` no longer takes the
    function that loads its style.
  - `await basicStyle(source, layers)`: it is asynchronous. `PmtilesOptions` and `MbtilesOptions` are `ArchiveOptions`.

- **Feature layers.** `layer.features` is a method, `layer.features()`, for the symbols too; `ExtrusionLayer.tileKeys`
  is `tileKeys()`; `addExtrusions` takes its options object (`addExtrusions({})`). A follow of `map.followWfs` has no
  `data` any more (the features are the layer's), and `FollowedWfs` is no longer generic. `volumeShapes`,
  `OgcFeaturesOptions`, `AltitudeReference`, `LabelCandidate`, `CandidateIcon` and `CandidateOverlap` are no longer
  exported.

- **Files read by the layers.** `parseCsv`, `parseWktGeometry`, `parseGpx`, `parseKml`, `parseTopoJson`,
  `parseShapefile`, `loadShapefile` and their types are gone: give the file to the layer, `data: { url, format }`. The
  exports `PMTiles`, `zxyToTileId`, `tileIdToZxy`, `mbtiles`, `mbtilesOf`, `SqliteFile`, `geoPackageOf`, `parseWkb`,
  `parseGeoPackageGeometry`, `parseNitf`, `blockPixels`, `jpegBlock`, `nitfGrid` and their types are gone (`addPmtiles`,
  `addMbtiles`, `addGeoPackage`, `addNitf` read the files). `openGeoPackage(url)` keeps `contents()` and
  `features(table)`: a table the file does not have is an error, and so is a file past 64 MB on a server that ignores
  range requests.

- **Models.** IFC and COLLADA files are given to `map.addModels({ url, format: 'ifc' | 'collada' })`: `loadIfc`,
  `IfcModel`, `IfcOptions`, `IfcProperties`, `WEB_IFC`, `storeyModel`, `placeIfc`, React's `<Ifc>`, `loadCollada`,
  `parseCollada`, `colladaImages` and React's `collada(url)` are gone. An `IfcElement`'s `type` is `class`. `setGlow({
  from, color })` and `setHighlight({ feature, color })` take one value, `position(index)` is
  `getInstancePosition(index)`, and `setInstances` no longer takes the altitudes' reference. `treeModel` and
  `coniferModel` are `addModels({ builtIn: 'broadleaved' })` and `'conifer'`.

- **3D Tiles and point clouds.** The option `tilesCache` and the `cachedMb` of `stats()` are gone: a tile unloaded past
  `memory` is asked again, from the browser's HTTP cache when its server allows it. `addPointCloud` no longer reads 3D
  Tiles (`addTiles3d` does); it has no `format` nor `maxFiles`, its layer no `url`, `format` nor `options`; `minZoom` is
  the zoom of the cells its `files(bbox, { signal })` is called for; `addPointCloud(vpcFiles(url))` takes the whole
  options; `featureAt(index, node)` gives a GeoJSON Feature; `CLASSIFICATIONS` and `ELEVATION_RAMP` are no longer
  exported. A malformed style throws.

- **Projections and tile grids.** `Crs` is a class; an application's own object is an `ApplicationCrs`.
  `lambertConformalConic`, `transverseMercator` and `polarStereographic` take the ellipsoid as `a` and `f` instead of
  `ellipsoid: [a, f]`. `wmtsGrid(url, layer, { matrixSet })` and `parseWmtsGrid(xml, layer, { matrixSet })` take the set
  in their options, `parseTileMatrixSet(json)` the JSON text; they are asynchronous and give a `TileMatrixSet`
  (`TileGrid`, `TileGridMatrix` and `lambert93Grid` are no longer exported). `ogcMapTiles(url, { tileMatrixSet,
  attribution })` gives the layer's options, to spread with your own.

- **Photos, videos and panoramas.** `addProjectedImage` and `addPanoramas` return their layer at once, not a `Promise`
  (`ready` once read). `Video.klv` is `getPackets()`; `klv` takes a URL or bytes, not packets already read; `VideoPlace`
  is gone. `CalibratedPanoramaOptions` and `PhotoPanoramaOptions` are `PanoramaOptions`. The second parameter of
  `photoModel` is required (`{}` for the defaults). `panoramaxSequence(sequence, { api, max, around })` is its only
  form, and `PANORAMAX_API` is no longer exported.

- **Wind.** `vectorTiles().streetWind(...)` is `map.addStreetWind({ styleUrl, layers, … })`, its `computed` the layer's
  `ready`, and React's `<StreetWind>` no longer sits under `<VectorTiles>`. On a flow layer `play()`, `pause()` and
  `playing` are `setPlaying(playing)` and `getPlaying()`, `field` and `setField` are `fields` and `setFields`.
  `windFields`, `windAt` and `flowFieldsFromImage` are methods of the map; `flowFieldFromImage` is gone
  (`flowFieldsFromImage` gives a list, of one field by default).

- **Military symbols.** `addMilitarySymbols(map, { provider: milsymbolProvider(ms), … })` replaces the option
  `milsymbol` (Python: `ref("milsymbol:provider")`); a symbol's `size` is the layer's only; `MilitaryHost`,
  `TacticalHost` and `MilsymbolOptions` are gone.

- **The map.** `map.firstPerson` is `map.getFirstPerson()` and `map.setFirstPerson()`, `map.canvas` is
  `map.getCanvas()`; `fitCamera` is gone (`fitBounds`). During a custom layer's draw, read `frame.camera`:
  `map.getCamera()` no longer works there. `TERRAIN_TILES_ATTRIBUTION` is gone (the relief gives its credits). The
  page's own basemap `'hillshade'` throws, as any unknown name.

- **Picking at a point answers what is drawn there**: lines, circles and a network's edges are no longer 8 pixels wider
  for the picking. A tolerance is the pick's `radius` (`GeoMap.hoverPicking.radius` for the hover).

- **Style expressions are MapLibre's everywhere**, the styles the page evaluated itself included (labels, volumes,
  roofs, military symbols). A map may change:
  - `<`, `<=`, `>` and `>=` between two types leave the feature out of a filter: `[">", ["get", "pop"], 1000]` no longer
    keeps `pop: "5000"`. Write `[">", ["to-number", ["get", "pop"]], 1000]`.
  - `to-number` reads an empty text, null and a missing property as 0; a text that is no number, without a fallback,
    gives no value (it gave 0).
  - A missing property equals null: `["==", ["get", "pop"], null]` keeps the features without `pop`. Add `["has",
    "pop"]` to leave them out.
  - `number`, `string` and `boolean` give no value when none of their arguments is of their type.
  - `interpolate-hcl` and `interpolate-lab` interpolate in their color space and `cubic-bezier` follows its curve.

- **A property a feature lacks, where a style needs a number, a text or a truth, is an evaluation error**, as in
  MapLibre: arithmetic, comparisons of order, `!`, `all`, `any`, the tests of `case`, `interpolate` and `step`, `rgb`,
  `upcase`, `length`… It counted as 0, false or an empty text. The property styled takes its default value whatever is
  around the error (a `coalesce` further out does not catch it), and a filter leaves the feature out. Legacy filters
  (`["<", "lanes", 2]`) are unchanged. Give the former value where the property is read, `["coalesce", ["get", "lanes"],
  0]`. Without it:
  - `"fill-opacity": ["/", ["get", "height"], 24]` hid a building without `height`, now opaque;
  - `["interpolate", ["linear"], ["get", "population"], 0, "#fff", …]` gave the first stop's color, now black;
  - `["case", ["<", ["get", "lanes"], 2], 1, 3]` gave 3, now the default; the filter `["!", ["get", "tunnel"]]` kept a
    road without `tunnel`, now left out (`["!", ["to-boolean", ["get", "tunnel"]]]` keeps it);
  - in a feature layer, a `radius` without a value gave 0, now 5, a line's `width` 1, a circle's `strokeColor` white; a
    volume's `color` is `#1c7ed6`, its `outlineWidth` 1.5, its `outlineColor` its color, its `ceilingReference` `'sea'`;
    a building's `color` is `#e4e1dc`, its `roofHeight` what its slopes make; a label's `haloColor` is white. A function
    giving `null` or `undefined` takes the same defaults;
  - a volume whose floor or ceiling has no value is not made: write `["coalesce", ["get", "floor"], 0]`.

- **A date in text has its year first, in four digits** (`Tiles3dOptions.time`, the features' `time`): `March 7, 2020`,
  `07/03/2020`, `2020.03.07` and a time on twelve hours are no dates; a time without a zone is in UTC. Write
  `2020-03-07` or `2020/03/07`.

- **Command line.** `npx isard-assets` is `npx isard assets`, with the same options. The `isard` commands refuse a value
  given to a switch (`--write=false`): leave the switch out.

- **Python.** `Map`'s options are keywords only (`center` no longer by position). `duration` is a keyword of `fly_to`
  and `ease_to`.

- **Types.** With `exactOptionalPropertyTypes`, code passing on an optional field (`MapReport.gpu`, `FeatureHit.node`)
  says `| undefined`; `GeoMap.getGestures()` answers `Filled<Gestures>`; `EffectProps` is `EffectOptions`; a picked
  vector feature's property may be `null`. `FeatureDataLayer`, `OgcTileset` and `OgcTilesOptions` are no longer
  exported.

- Python: `set_data` and `remove` raise `KeyError` for an unknown id and `TypeError` for a handle, where they did
  nothing. `ref(…)` to a name isard does not export is an error. A Python function as a layer's option is a `TypeError`
  (`prop` or `js` instead), and `values` with data the page holds a `ValueError`: both were ignored.
- **What was ignored is an error, told at the call**: `map.on` with an event the map does not have (`'load'`) or a
  listener that is no function, `data` that is no GeoJSON (a URL: `map.load`), a `before` that is not on the map, a
  camera's `center` that is no position, a date's text that is none, `GeoMap.create` without its element, and a color
  that is not a CSS color in a style, a ramp or `background` (drawn black before).

### Added

- A transverse Mercator whose origin is not on the equator is read, from a proj4 definition or a `.prj`: Ireland's
  EPSG:2157, Portugal's EPSG:3763.
- Documentation: debugging, running one test, why Rust, what stays in TypeScript.
- What `isard/ui` is written with is public, for a control or an overlay of yours: `map.attachOverlay`, `detachOverlay`,
  `positionOverlay` and `Positioned`, `map.localMatrix`, `map.assetsUrl`, `controlButton`, `addStyle`, `MapListeners`,
  `prepareServices`, `scaleBar` (`ScaleBarShown`), `minimapView` (`MinimapCamera`), `minimapOutline`, `stepAtOrBefore`, `coordinatesText`,
  `utmCoordinatesText`, `mgrsCoordinatesText`. `map.addControl` does nothing on a destroyed map.

- `setFilter(layer, filter)` and `getFilter(layer)` on a vector layer (Python: `set_filter`), as MapLibre's: the
  features a style layer draws, changed after its creation. Panoramax's photos and sequences are filtered with it by
  date or kind (360° or flat).

- `terrain: { url: 'https://…/mnt.gpkg' }`: a GeoPackage's elevations (the tiled gridded coverage extension, OGC
  17-066r1) as the relief or one of its `sources`, read by range requests in their own CRS; `format: 'geopackage'` for a
  URL without the extension.

- `addSplats` and `isard splat-tiles` read SOG version 3, which `splat-transform` writes by default, beside version 2,
  and files whose zip entries are deflated.

- `map.altitudeAboveSea(lonLat)` (Python: `altitude_above_sea`): the relief's altitude above the sea, where
  `elevationAt` gives its height as it is drawn, above the ellipsoid when the geoid raises it (the IGN's relief).

- The native application zooms in by a level on a double click or a double tap (out with Shift), and a finger's tap
  prints the feature under it; `isard reproject` writes a BigTIFF past 4 GB of samples.

- `npx isard …` runs isard's command line from the npm package, without Rust: its binary for macOS, Linux and Windows
  comes in an optional dependency (`isard-cli-…`), the machine's only. `ISARD_BINARY` names another binary.

- `VectorLayer.setOpacity(opacity)`, `getOpacity()` and the `opacity` option of `tiles.vectors()`: the layer's fills and
  lines shown through as one image, without drawing its tiles again. Its buildings and circles keep their own.

- `vectors({ extraLayers })` (`<Geometry extraLayers>`): style layers of the style's source drawn after the style's own;
  a `fill-extrusion` layer raises the buildings a style draws flat (PLAN IGN's `bati_surf`).

- A style's `raster` layers (a hillshade or an ortho mixed with its vectors) are drawn under the style's vector layer;
  their sources are read from a TileJSON `url` too. `"scheme": "tms"` is followed for raster and vector sources, and
  `{-y}` is taken in a tile URL.

- `addLines`, `addCircles` and `addFills` read files themselves: `data: { url | bytes | parts, format }`, `format` one
  of `geojson`, `kml`, `gpx`, `csv`, `topojson`, `shapefile`. The layer starts empty; `whenLoaded()` resolves once its
  file is drawn. A bare GeoJSON geometry is read as a feature, and a CSV's WKT may hold collections and `POINTZ (…)`.

- `addModels({ format: 'ifc' })`: an IFC model arrives storey by storey, placed where its file says. `setStoreys(i)`,
  `getStoreys()` and the option `storeys` show it up to a storey, `getIfc()` gives its place, storeys and elements, and
  a picked element's feature carries its class, name, storey and, with `pickFeature`, its property sets, those of its
  type included. IFC4X3's facilities and their parts are read.

- `addModels({ builtIn })`: a model isard makes in place of a file (`'broadleaved'`, `'conifer'`, a street lamp, a bus
  shelter, a waste basket, a post box, a Wallace fountain, bicycle racks, a bench).

- `'ellipsoid'` for `altitudeReference`, `floorReference` and `ceilingReference`: a height above the ellipsoid, as a
  GNSS receiver gives it, for models, volumes, the clipping volume, projected images, videos and lines.

- `Tiles3dLayer.coverage(area)`: where the layer's tiles stand inside a box, read from its tilesets there.

- `Panoramas.setOpacity` and `getOpacity`; `Video.getCamera`, `getCorners` and `getOpacity`; a photo and a video take
  `before`.

- `registerCrs(name, '+proj=…')`: a proj4 definition on WGS 84's datum or NAD83, in metres (Lambert conformal conic,
  transverse Mercator, UTM, polar stereographic), read by isard itself. Any other method, datum or unit is refused by
  name. Lambert-93 is known by its codes on RGF93 v2 and v2b too (EPSG:9793, 9794).

- `addCrsGrid`'s `extent` keeps the grid to an area (by default Lambert-93's area of use for Lambert-93) and `footprint`
  shades it.

- The style expressions `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `to-rgba`, `slice`, `index-of`, `let`, `var`,
  `interpolate-hcl`, `interpolate-lab` and `cubic-bezier` (#461 to #464).

- Blurred circles (#465): `addCircles`' `blur`, and `circle-blur` in a vector style.

- The Géoplateforme's services, open and without a key: `geoplateformeReverseGeocode`, `geoplateformeRoute`,
  `geoplateformeIsochrone` and `geoplateformeElevations`. Catalogs: `wmtsCapabilities(url)`,
  `parseWmtsCapabilities(xml)` and `ogcCollections(url)`.

- `archiveDescription(url)` (`isard`, `isard/formats`): the type, levels, bounds and metadata of a PMTiles or MBTiles
  file, without adding it.

- A contract to draw military symbols without milsymbol, `MilitarySymbolProvider`: a symbol code, a size and the
  symbol's fields in, an image and its anchor out.

- A raster in another grid, a COG included, can be masked by vector tiles or by another raster, and mask one; the edge
  of a vector mask is as sharp as the ground at any zoom.

- `addRaster`'s `corners`: a grid known by its four corners alone.

- More files read: MBTiles deduplicated by Planetiler, SQLite tables without row ids, NITF 2.0 and NSIF 1.0 (STANAG
  4545), glTF with `EXT_texture_webp`, and glTF files that require `EXT_mesh_features` or `EXT_structural_metadata`.

- `Grid.member` and `WindComponents.member`: the member of an ensemble (GRIB2's perturbation number, NetCDF's
  `realization`).

- The clock runs backwards at a negative `speed`: it loops from the range's end, or stops at its start.

- Getters for what was only set: `getStyle()` and `getValues()` of the feature layers, `getStyle()` and `getMask()` of a
  raster, `getGlow`, `getHighlight`, `getInstances`, `getDrape` and `getAnimation` of a model layer, `getValues`,
  `getCosts`, `getEdgeWidths` and `getStyle` of a network, `getPaintProperty` and `getLayoutProperty` of a vector layer,
  those of `GroundLayer`, `ShaderLayer` and `Effect.values`. `NetworkLayer.setValues(undefined)` draws every node
  unreached; `addEffect` takes `enabled`.

- `isard/react` exports `<Extrusions>`, `<Symbols>` and `<Volumes>` beside `<Circles>`, `<Fills>` and `<Lines>`;
  `<isard-map>` tells `isard-time`.

- Python: each option a typed keyword on `Map` and its `add_…` methods, and `set_clip_volume`, `set_orthographic`,
  `set_sky`, `set_atmosphere`, `set_loading`, `set_collisions`, `get_quality`, `set_quality`, `set_target_frame_rate`,
  `project`, `unproject`, `surface_at`, `get_camera`, `get_bounds`, `get_first_person`, `add_ground` and
  `add_shader_layer`.

- The native application (`apps/native`), on wgpu and on Metal alike: icons and labels of the basemap, models, point
  clouds, photos and videos in the scene, panoramas, the wind, NITF and WebP images, rasters in Lambert-93, trees, lamps
  and street furniture, military symbols and tactical graphics, viewsheds, picking (`--pick X,Y`), and the page's
  gestures and flights. `--tiles3d` and `--pointcloud` take a file's path too. `--help` lists its options.

- `isard reproject` marks what a GeoTIFF's source image does not reach: its no-data value, NaN for floats, an alpha band
  for three bands of integers.

- The examples *3D Tiles in Draco* and, with both grids side by side, *Lambert-93*.
- Pull requests that touch the Rust run the crates' benchmarks against main (`bun run perf:crates`, the Performance
  workflow), with the tiles a view asks for and the draws of a small scene. The table is in the job's summary; it blocks
  nothing.
- A geometry alone is a layer's `data`, as GeoJSON allows. `GeoMap.create` takes an element's `id`. The camera reads
  `center: { lng, lat }` and `flyTo({ center, zoom, duration })` as MapLibre writes them (the types `CameraCenter`,
  `CameraTarget` and `CameraMove`), the `camera` of `<IsardMap>` and of `<isard-map>` too; `getCamera` gives a pair.
- `setVisible(visible)` on every layer handle, with the option `visible` at creation: 3D Tiles, models, point clouds,
  rasters, networks, flows, street wind, projected images, videos, panoramas, custom layers (`addCustomLayer`,
  `addThreeLayer`) and `VectorTiles` had none. A hidden layer is not drawn, not picked and asks for no new tile; it
  keeps what it holds. A hidden raster layer still masks the others (`setMask({ raster })`), its tiles loaded for that,
  as do the polygons of a hidden `VectorTiles` (`setMask({ vectorTiles, layer })`), which made the raster vanish; it is
  no longer draped on the 3D layers.
- `VectorTiles.setVisible` holds for the layers made after it too, and a layer hidden by its own `setVisible` stays
  hidden when they are shown again; `VectorTiles.getVisible()`, and `visible` on `<VectorTiles>` in React.
- The map's `error` event (`map.on('error')`, `onMapError` in React, `isard-error` on `<isard-map>`): a layer's tiles or
  file, the relief that could not be loaded, with the layer, the URL and the message, keys and passwords left out. Once
  for a server that is down; the console says it when nobody listens. Nothing for a layer removed or a file replaced
  meanwhile. `isard-error` has the same `detail` for a map that could not be created, which was the error alone: read
  `event.detail.error`.

### Changed

- `addTiles3d` and its `setStyle` refuse an option of another type with an error naming it: a number given as text
  (`opacity: '0.5'`), which was converted, a `time` that is not an object.
- 3D Tiles: an option of the style given `undefined` or `null` is at its default. An `opacity` or a
  `maxScreenSpaceError` given so to `setStyle` was sent as no number, or 0.
- The errors of a point cloud's, a network's and a flow's style name the option of a wrong type, no longer a place in a
  JSON.
- TypeScript: the options of `addPointCloud` and `addNetwork`, and the `colors` of `addFlow`, take an explicit
  `undefined` (`exactOptionalPropertyTypes`).
- Python: the types of `add_tiles3d`'s `time` (a `dict`) and of `add_flow`'s `colors` (a `list`) are stated.
- The color of a vector style's layer, when it is the same for all its features at every zoom, changes at the next frame:
  one value sent to the GPU, its tiles no longer styled again. They still are for a layer with a pattern, a
  `fill-outline-color` or an opacity per feature; such a property set after a change of color shows the former color
  until its tiles come back.
- Hiding a whole vector layer (`setVisible(false)`) brings its basemap's labels down from the roofs to the ground; they
  stayed at the height of buildings no longer shown.
- The visibility, the opacity, the zooms and the filter of lines, circles, fills and volumes change without calling the
  functions of their style again for each feature.
- The npm package's generated files are under `dist/generated/` (`dist/wasm/*` is `dist/generated/wasm/*`). The entry
  points, the `.wasm` files and the workers keep their URLs: only a page that loads an inner file by its URL changes.
- Setting a vector tile layer's constant opacity, its translation or an unchanged value no longer computes the tiles'
  styles again. The tiles no longer carry the data of a drawing of fills that no layer used.
- `klvCamera` and `klvCameraAt` throw what `groundAt` throws, taken for an unknown altitude before. `readGrids`
  rejects an argument that is neither a URL, an `ArrayBuffer` nor a `Uint8Array`; it requested the page's own URL.
- Warnings for `["zoom"]` in a feature layer's style, `currency` and `unit` of `number-format`, and the vector sources
  of a style after the first.
- `geoplateformeWmts` takes the first level of its matrix set as `minZoom` (`PM_6_16`): no request under it.
- A TIFF's unused fields are no longer requested; an elevation tile that arrives no longer recomposes the pages of its
  neighbours.
- PyPI's package is published after npm's, which its widget loads. The documentation site asks Google for no font.
- NITF images: their JPEG blocks decoded faster (8 % measured in WebAssembly), the module 44 KB heavier (gzipped).

- Military symbols: milsymbol 3.0.7's drawings, in Rust as in Python's notebooks.

- Native network: HTTPS by aws-lc, `ureq`'s and `rustls`'s default (post-quantum key exchange), no longer by ring.

- In a tilted view, the texts along lines (street and river names) lie on the ground, as MapLibre draws them, instead of
  facing the screen: a street running away from the camera shows its name where it had no room for it. A style that says
  `text-pitch-alignment: viewport` keeps them facing the screen. Towards the horizon, where the ground is too flat to
  read, they no longer show.

- Natively, the network's cache follows HTTP (RFC 9111) instead of giving back any answer it holds, whatever its age:
  `Cache-Control` (`max-age`, `no-store`, `no-cache`, `must-revalidate`, `stale-while-revalidate`), `Expires`, `Age` and
  `Vary` are read, an expired answer is asked again with its `ETag` and `Last-Modified`, a stale one is given while it
  is asked again, and offline the answer kept is given unless its server forbids it. An answer without a lifetime is
  fresh for a tenth of the time since its last change, or for an hour. A range of a file that changed since is asked
  again, one reached through a redirect is kept no longer than the redirect allows, and a server that fails or takes more
  than a second does not hold up what is kept. The disk cache holds 1 GB and deletes its least recently used entries; an
  answer larger than an eighth of it is not kept, and a write that fails is reported once.
  `Network::new` without a folder keeps its answers in memory (64 MB); `Network::with_cache` takes the application's
  own `Cache` (a new port of `isard-system`), a `native::cache::DiskCache` of another budget, or none
  (`isard-native --no-cache`). `Request::reload` goes past the cache natively too. The files of the cache before are
  neither read nor deleted: delete the folder once (`~/Library/Caches/isard-native`, `~/.cache/isard-native`,
  `%LOCALAPPDATA%\isard-native`) to get their space back.

- `isard reproject` averages the source's pixels when the target's are coarser, instead of reading the four around each
  center, and weighs the other neighbours beside a pixel without data, as `gdalwarp` does; colors weigh by their alpha,
  and a mean that falls on the no-data value moves to the value beside it. Four bands are RGBA only where the file
  declares an alpha (TIFF's `ExtraSamples`): red, green, blue and infrared keep their no-data value. `isard inspect
  --chunk` reports an error when several nodes have a chunk of that size.

- What the engine refuses is thrown as an `Error` whose message begins with `isard:`, where some calls threw a text. A
  setting or a line of sight refused is not kept, one set while the GPU is lost is told in the console and left out of
  the map restored, and a map refused at its creation leaves neither canvas nor engine in the page.

- `setClipVolume`, `setViewshed`, `body` and `atmosphere` keep a copy of what they were given: changing the object
  afterwards changes nothing until it is set again.

- A vector style's fills and lines are drawn into the ground's pages, on flat ground as over the relief, and cost
  nothing in a frame where nothing changed. A line's width stays within 41 % of the style's between two levels, and is
  narrower far away in a tilted view; the circles face the screen and are smaller far away, as MapLibre's
  `circle-pitch-scale: map`. A dash has its line's caps, and `line-dasharray` is read up to four lengths. The fills over
  the relief are no longer in the features' ids the effects read (`ids: true`).

- A MapLibre style with a source that cannot be read is drawn without that source's layers, the reason in the console,
  instead of being refused.

- Changing `line-cap`, `line-join`, `line-miter-limit`, or a fill's outline from one color to another, does less work.

- The raster layers on the ground are composed once a tile, whatever their number, and shimmer less toward the horizon.

- A vector basemap draws its fills and lines before its sprites and glyphs are there, its labels following; labels are
  placed in MapLibre's order. Tiles are asked again after 1 s, doubled up to 30 s, and a request no longer needed is
  cancelled after 250 ms. A range of glyphs that failed is asked again after the same pauses. What a server refuses
  (401, 403) is asked again too, the page's credentials being perhaps renewed.

- The vector tiles that are not among the view's first are fetched at the `'low'` priority, so that the screen's center
  comes first where connections are few.

- Decoding, file reading and styling run in the workers' Rust: styling a tile of Paris under Liberty takes 45 % less
  time, a CSV of 200,000 rows 74 ms instead of 115. A view that moves writes nothing to the GPU for the model layers.

- One upload budget for the whole frame, 4 ms shared by every layer.

- A 3D Tiles tile is asked once wanted 200 ms while the camera moves. With `orthographic`, the 3D Tiles and point clouds
  far from the center are as detailed as near ones. Tilted views are refined a little further before the limit of tiles
  drawn is met.

- A layer whose creation failed keeps its place in the order; `moveLayer` with a `before` that failed puts it on top.

- `gpulost` is told once the new engine draws, with `restored`: false when the browser gives no new device.

- A model's animation carries on from where it was when the same animation object is given again.

- `map.setSpec` reads the files of a description before it changes the layers: one that cannot be read rejects and
  leaves the layers as they were. Descriptions given one after the other are applied in that order. It sets a flow
  layer's `clock`, a model layer's `storeys`, `glow` and `highlight` and a ground layer's `bounds` in place, and makes a
  layer anew where its `field` or `altitudeReference` changed (the change was dropped).

- `map.whenIdle()` and `layer.ready` resolve when the map is destroyed, where they never ended.

- PMTiles and MBTiles images are asked down to their own deepest level (19 before) and stretched past it. An MBTiles
  file whose metadata gives no `maxzoom` is read down to the deepest level of its tiles; one without a table of tiles is
  an error instead of a blank map.

- NITF images are placed by the centers of their corner pixels, as the standard and GDAL have them (half a pixel's
  move); files laid band after band are read, and the last blocks' padding is no longer drawn.

- Colors of files: a COG with a palette is drawn in its colors instead of its indices as greys, one where 0 is white is
  no longer inverted, a COLLADA material follows its `opaque` mode, and the default grey of a COG without overviews
  comes from 16 of its tiles instead of all.

- A Shapefile whose `.prj` or `.dbf` the server fails to give (5xx) is an error, instead of features placed or described
  without it. One that is missing (403, 404, 410) is as before.

- The MGRS grid far out draws the zones and bands of the whole Earth; `MgrsGrid.ready` and `CrsGrid.ready` say when a
  grid is drawn. `sunPosition` takes milliseconds too.

- `["id"]`, `["geometry-type"]` and a filter's `$type` are read from the features in the feature layers, labels, volumes
  and military symbols; the feature layers report the operators isard does not know.

- `followWfs`: `kept` counts the tiles out of view alone, as documented; those in view were counted in it.

- The street wind downloads its tiles together, 64 at most (a shallower level past that), and solves 1024 cells a side
  at most.

- A ground or shader layer's uniforms are 0 until they are set, and its errors name the layer. Past 255 layers with
  features' ids, the console says that the effects are drawn without them.

- An immersive session's texels outside the eyes' viewports are transparent, where they were opaque black.

- Trees: ginkgo is drawn broadleaved; calocedrus, thujopsis, cupressocyparis and sciadopitys as conifers.

- `isard-native`: the sun is that of the view's center instead of always Grenoble's, and the globe under the tiles is
  the web's grey until a basemap colors it. It refuses `--pick` and `--fly` without `--screenshot`, `--profile` with it,
  and a size or pixel ratio not over 0; `--help` is printed on the standard output with exit code 0, and an error ends
  with exit code 1.

- For those who build on the Rust crates: they are organized by level (`crates/domain`, `crates/technique`,
  `crates/systems`, the WebAssembly modules in `bindings/`), the public API is declared once in Rust and generated for
  TypeScript, React, the web component and Python, and the page and the native application share one frame and one
  renderer.

- An XML file (KML, GPX, COLLADA, a WMTS's capabilities) not in UTF-8 is refused wherever its other bytes are, a comment
  or an attribute's name too, with the error `cannot decode input using UTF-8`: only those in what is read counted.
- The buildings, the 3D Tiles and the relief are drawn once a frame while the camera moves, no longer twice, unless a
  sun, a viewshed, splats, labels hidden behind the buildings, an effect or a custom layer read the scene's depth. The
  sun's shadows and the night are not worked out for the sky nor past the ground they cover.
- The native application on Metal holds no memory for the samples of its frames on an Apple GPU, and takes
  `--no-antialias`, as the page's `antialias: false`, on both backends.
- A layer's setter given the number, the text or the boolean the layer has already (`setStyle({ opacity })`,
  `setVisible`, `setPaintProperty`) sends nothing and draws no frame, as MapLibre's. A function given again is still
  called again.
- A layer of `create({ layers })` that cannot be added no longer makes `create` reject: the map is there without it, and
  the `error` event tells it. `map.load` and `map.setSpec` still reject.
- `quality: 'auto'` keeps the map fluid when the GPU is busy with another application too. A slow move is drawn with fewer
  pixels within a second, the still map sharp again; the levels (`'medium'`, `'low'`) come after, and at once when it is
  the page that is slow. It goes back up by itself once the frames are fast: the `'quality'` event also tells a level up.
- A raster layer or a relief whose server is down or silent is told once; it was not at all. The 3D Tiles, the point
  clouds, the vector tiles, the features followed and the street wind are told once too, no longer at each retry. The
  next failure of the layer is told once something of it has loaded since, a minute later at the earliest.
- The tiles of a file (COG, PMTiles, MBTiles, GeoPackage, NITF) that cannot be read are told by the `error` event alone,
  with the reason; the console repeated it.
- The street wind's failures go to the `error` event; they were on the console alone.
- `followWfs` no longer tells a tile with nothing there (404, 410, 204) as an error.
- A point cloud's or a tileset's URL refused by `setAllowedOrigins` is told once, by the rule itself, no longer by the
  layer too; a Virtual Point Cloud that cannot be read is told with its URL.
- The page's own requests (a WFS followed, glyphs, services, files) fail when a server stays silent for 30 seconds,
  as the native client's. A request waiting for a free connection to a server that answers others does not.
- The files of a vector basemap's style (the style, a TileJSON, a sprite) fail after 30 seconds without an answer, or two
  minutes in all.
- Over relief, a tile whose ground is known to stand out of view is no longer downloaded: the selection took the sea's
  level as the lowest ground under every tile, and a view of a plateau or a summit asked for tiles past its horizon and
  beside the screen. The same picture of a building at 1,470 m takes about 250 requests instead of 434.

### Fixed

- A layer the engine has but cannot finish (the mask of a raster, the first frame of a video) is taken off it: it stayed
  drawn, with nothing to remove it by.
- While the GPU is lost, a wrong style given to a point cloud, a network, a flow or a street wind layer is refused at
  once, as at any other time. It was accepted, and the layer left out when the map came back.
- A 3D Tiles style the page spoiled without `setStyle` (`layer.getStyle().color = '…'`) no longer keeps the map from
  coming back after the GPU was lost: that layer alone is left out, and told.
- Data in metres that does not name its CRS (a Lambert-93 GeoJSON or CSV) drew nothing without a word: the console says
  it once, with the option to give (`crs: 'EPSG:2154'`).
- A CSV that is not UTF-8 is read as Windows-1252, as a Shapefile's attributes: « Orléans » in a file saved by Excel no
  longer loses its accent.
- Damaged or malicious files are refused with an error instead of taking the memory: a zipped Shapefile or a TopoJSON
  out of proportion with its size, a GRIB2 grid of more than 256 MB, a Draco stream whose points share few values, a
  COG's tile longer than any tile. A LAZ file whose two record sizes disagree is refused, no longer drawn as noise; so
  is a GeoTIFF whose pixels have no size.
- A model given as a `.gltf` (JSON) is said to be one, with what to do.

- A basemap's labels go up on the roofs or down to the ground as soon as its buildings are shown, hidden, added or
  removed; they waited for the camera to stop.
- The street wind downloads its tiles as the other layers do: given up when the server hangs, asked again when it fails
  a moment. One tile that fails no longer loses the whole square, and a style's PMTiles and MBTiles sources are read.
- `followWfs` no longer asks for ever what the server refuses (a type name it does not know, HTTP 400) or answers with
  something other than features.
- `geoplateformeWfs`, and `geoplateforme_wfs` in Python, get every feature from a server that gives fewer in one answer
  than the 5000 asked; they stopped after the first page.

- The MGRS grid has Norway's and Svalbard's zones (31V and 32V, 31X to 37X), as the coordinates written by `toMgrs`; a
  view too wide for its step takes a coarser one instead of no lines.
- A network's color ramp that stops short of 0 or 1 is no longer stretched. Tactical graphics across the antimeridian
  no longer go round the Earth; 30-digit SIDCs and those of versions 11 and 12 are drawn.
- MapLibre styles: the `base` of a function of zoom and property applies to the zoom, an empty filter lets everything
  through, `number-format` digits are bounded. WFS: a parameter given replaces the URL's whatever its case.
- **Security**: the HTML of a server's attribution (OGC API, a style's sources) could run in the page: it is rebuilt
  from allowed elements, a tileset's shown as text.
- Limits (`minZoom`, `maxZoom`, `maxPitch`) set after a gesture are kept; a flight past a limit is planned to the
  limit. An orthographic view keeps its zoom when the relief arrives.
- On a projected map, the arrow keys move along the screen, the sun's shadows and the viewsheds' cones follow the true
  north.
- Heights and visibility over a mesh above 2000 m are found, and read within 2 cm (up to 24 cm off before). A
  longitude past 180° gives its UTM zone; altitudes a file says above the ellipsoid are not lifted by the geoid, in
  Lambert-93 too; panoramas in every French grid take the geoid; `isard heights` says how many points are outside its
  grids.
- A relief composed of several sources has no pits along the edge of a source's coverage; one of a single height
  within bounds or a mask is drawn to level 15.
- Zooming out over vector tiles leaves no hole beside the tiles already drawn; labels removed before the style loads
  stay removed.
- 3D Tiles whose tilesets nest are refined in views of many tiles. Layers on both sides of a swipe no longer cut each
  other's translucent lines.
- KTX2 images whose sides are not multiples of 4 are drawn. Clips on mirrored glTF nodes no longer turn them round.
  All the GPU memory of Gaussian splats counts in the budget.
- A corridor of `addVolumes` keeps its width where its line turns back; an IFC model placed by its `IfcSite` takes the
  site's own placement; a sloped roof cut by a tile has no step on the relief.
- Point clouds: Potree 1.8's attributes are read, a chunk that does not decode is not downloaded again and again, a
  hierarchy page too large is an error, a file across the antimeridian stands at its place.
- KML: points with spaces after their commas, rings left open. GeoJSON: a collection's `properties` make no feature.
  TopoJSON: an empty point is not at 0, 0. GeoArrow: offsets that go back are an error. NITF: images not of 8 bits are
  an error, a CADRG frame's empty pixels are transparent. TIFF: complex samples are an error.
- After a GPU loss, a raster cut by another keeps its mask; during it, `memory()`, `stats()` and the panels answer
  empty instead of throwing.
- `hoverfeature` is emitted while the pointer moves on slow GPUs too; three fingers no longer pan three times too far.
  `setSpec`: a refused description leaves no layer behind, `time` is applied; `background` taken away goes back to the
  default in React and the web component.
- Wind: a field across the antimeridian has its particles on both sides, no trails left in the streets when a square
  fails. `geoplateformeElevations`: an answer with fewer altitudes than points is an error. A raster tile whose second
  attempt hangs is given up after 10 s.
- Native application: files are read without blocking the window, a surface out of date is made again, a hidden window
  draws nothing; photos follow their EXIF orientation; paths with `#`, `%` or spaces are found; reprojected rasters
  are drawn on Metal.
- On a flat map, the altitudes read back from the screen (a point clicked on the relief, a measure, the ground under the
  cursor) are right far north or south of the view's center: they were read by the scale at the center, 1 % off some
  50 km from Paris, 5 to 9 % at the ends of a view of the whole of France.
- A summit as high as the eye or higher is found under the pointer, to click it, grab it or turn around it.

- Dashed lines of a MapLibre style with `line-cap: square` keep their dashes at their length, as MapLibre does: each
  was half a width longer at both ends, which filled the short gaps.

- A `.dbf` without a `.cpg` whose header gives DOS code page 437 or 850 by another code than 1 and 2 shows its accents,
  as in GDAL: it was read as Windows-1252.

- A style's color mixing two ways of writing (`rgb(1, 2 3)`, `hsl(120, 100, 50)`, `rgb(1 2 3 0.5)`) is not a color, as
  in MapLibre: the property takes its default.

- SOG files of older converters, whose codebooks start with a null, show the splats of that entry at their size and in
  their color, as PlayCanvas does: the entry was read as 0.

- Fills, lines and other layers declared under texts (`symbols`) stay under a vector basemap's labels, from Python, React
  and `map.setSpec`: they were put right under the texts, over these labels. Only the layers out of their place move.

- `addGround`: the offsets given to the shader are exact near the anchor whatever the bounds; with those of the whole
  world, the default, they went by steps of 2.4 m.

- KTX2 textures compressed as ETC1S (3D Tiles, glTF) show their right colors at every mip level: they are given to the
  GPU as ETC2 or BC1, no longer as ASTC or BC7, which the transcoder got wrong away from the finest level.

- Examples: Elevation profile and Measure gave altitudes 44 to 53 m too high, and the Python Rising water depths some 44
  m too small: they read altitudes above the sea. Rising water no longer raises cemeteries and sports grounds to 8 m.
  Panoramax removes the panoramas of the sequence left, and the last photo clicked wins. The IFC examples write the
  file's names as text, not HTML. In React, a dropped Shapefile has its outlines and tells its errors.

- React: a `<Layer>`, `<Geometry>` or `<CustomLayer>` whose `order` rises above the others goes over them, still under
  the basemap's labels; a `<CustomLayer>` given another `layer` keeps its latest `order`; a `<Panel>`'s `heading`,
  `pitch` or `height` taken away goes back to 0. Unmounting a map with a `<Photo>` or `<Panoramas>` no longer throws.

- React: `<IsardMap>` listens only to the events whose prop is given: without `onHover` or `onHoverFeature`, a still map
  no longer draws and picks at each move of the pointer.

- Python: layers keep the notebook's order after one is made again or the list reordered; `values` taken away with new
  data no longer color the new features; a geometry alone given as a dict or a JSON string is drawn; deep geometries in
  an answer keep their positions.

- Python: a layer option may hold a handle, a `ref`, a date or bytes (`before=layer`, `drape={"raster": layer}`): the
  layer is then made in the page and its handle returned.

- `addCrsGrid` with `EPSG:3857` over a view that holds a pole: its lines end at Web Mercator's square (its step grew to
  50 000 km).

- Models on the globe away from the view's center, and on conic planes (Lambert-93, polar grids): their size and their
  altitude, which were those of the center's latitude (a satellite over the equator drawn at 278 km for 400 seen from
  46° north).

- Circles with `alignment: 'map'` show on the globe; a circle with a transparent fill and a stroke has no grey ring any
  more. Gaussian splats are drawn from the farthest in the orthographic view. A ground layer across the 180° meridian
  shows on both sides. Networks colored by a value: an edge of one value is not darkened as a contour line. Point clouds
  colored by altitude on another body than the Earth: its own curvature.

- `fill-extrusion-pattern` stands upright on the walls (it was upside down). A pattern shows alone but over the last
  fifth of a zoom, where it fades into the next one's: two were always mixed.

- `<IsardMap>` and `<isard-map>` with a `preset`: a change of `hillshade` keeps the preset's basemap, and `terrain` or
  `projection` taken away gives the preset's back. `enterXR`: a session whose GPU was lost
  while it started ends.

- `isard reproject`: to Web Mercator, it stops at ±85.05° (a world raster came out stretched towards the poles); a polar
  image to longitudes and latitudes, or to Web Mercator, covers every longitude, and ends at the pole in the first; the
  alpha band written is declared, and the holes of an RGBA image with a no-data value stay transparent; both poles of a
  GeoJSON are refused into Web Mercator, where the north one was accepted.

- `isard splat-tiles`: its tiles follow the glTF and `KHR_gaussian_splatting` schemas, their levels of detail are
  replaced at the size intended, and the command says how many splats were merged away at the deepest level. `isard
  assets` stops at the first file that fails.

- The native application: a drag that comes back to its start is no longer a click; `--no-cache` applies to videos,
  whose temporary copy is deleted on closing, Cmd+Q included; `--fly` prints the time of the last loading frame.

- 3D Tiles: the untextured walls are lit from the north-west as the extruded buildings, no longer from the opposite
  side.

- Gaussian splats of 256 m or more, and very small ones, are drawn; those of a linear `colorSpace` have their colors.

- glTF: the feature IDs given by a later set, or by the vertices' own numbers, are read; the normals of points follow a
  scale of its own on each axis. COLLADA: a concave polygon covers its own ground only, an accessor's `offset` is read,
  a textured material is no longer darkened.

- `line-blur` as MapLibre's, a blur of 1 pixel included; a network's lines are as wide as asked, 1 pixel wider before.

- Shapefile: the records marked deleted are left out, the fields' names follow the file's encoding, a file without a
  `.cpg` follows the code page its `.dbf` names (437, 850). GeoJSON and TopoJSON with a byte order mark are read; an
  `id` on a collection is no longer a feature. GeoArrow's empty points have no position, a measure (`x, y, m`) is no
  longer a height. A KTX2 image whose sides are not multiples of 4 is drawn.

- `setQuality('auto')` on a map made with another quality adapts it; an immersive session ends with its map or its GPU
  device, and one left while it starts no longer pauses the map; a map destroyed starts no worker again; a report counts
  its own page's requests only.

- `<IsardMap>` and `<isard-map>`: `hillshade` changes the default basemap too, and `basemap` taken away gives it back.

- On the globe, the arrow keys keep its size on screen, as a drag does.

- Panoramas on both sides of the 180° meridian (Fiji): the nearest one and the one ahead are found across it.

- `readGrids`: rejected when the map is destroyed or its GPU lost before the end, instead of never settling.

- `addModels` of an IFC file with `altitudeReference: 'ellipsoid'`: its elevation above the sea is turned into a height
  above the ellipsoid (the building stood some 45 m too low in France).

- React: `<Popup onOpen>` is called the first time the popup opens; `<Panoramas>` that do not load leave no empty layer
  on the map.

- A flow layer refuses a color that is not a CSS color, by its name, instead of drawing it transparent; a JPEG with fill
  bytes before a marker keeps its size and its orientation.

- Vector tiles in another grid (`regrid:`, OGC API tiles in Lambert-93 or polar): the long sides of their polygons bend
  as in the source's projection, instead of parting from the next tile's.

- An error thrown by a 3D Tiles layer's `featureColor` is said once in the console instead of being passed over; an
  immersive session's textures are let go at its end.

- Two fingers put down and lifted are no longer a click; the search control reads `2.35,48.85`; a marker's popup opens
  from the keyboard; a marker's own `display` is kept.

- Python: a shapely geometry is drawn; missing numbers inside lists are read; `geoplateforme_wfs` reads every page where
  the server writes its count as a text.

- A text's lines leave out the spaces round them; an icon fitted to its text follows `icon-offset`; a custom shader's
  uniform named by a word WGSL reserves is refused by its name; a SQLite key past 2^53 finds its own row.

- A style's labels as MapLibre's: `text-letter-spacing` is drawn; `symbol-placement: line-center` and `symbol-sort-key`
  (in each tile) are read; the `{tokens}` of a `text-field` or an `icon-image` written with `stops` are replaced; a
  polygon is labelled at its pole of inaccessibility, each of a multipolygon, no longer on its outline.

- A style's filters on `$id` hold; `line-dasharray` of an odd count joins its last dash to its first (`[2, 4, 2]` is a
  dash of 4 and a gap of 4); a list or an object as text is written as JSON; `to-color` reads a list of channels.

- COG: an image whose colors are multiplied by its alpha (`ExtraSamples` 1) is no longer drawn too dark at its
  transparent edges; one stored south up is refused with an error.

- Military graphics: the 2525C letters `SAO---`, an area of operations, are drawn.

- A coordinate grid whose `extent` crosses the antimeridian goes the short way. A damaged PMTiles entry of length 0 no
  longer spoils the reading of the whole file.

- GRIB2: a field over an interval (an accumulation, a gust) is dated at the interval's end, not at its start; the first
  values of spatial differences are read unsigned, and a constant field without groups is read. NetCDF: `degreesN` and
  `degreesE` are read; a grid whose `x` and `y` are in metres, and a time in another calendar than the standard one, are
  errors instead of wrong places and dates.

- A drone video whose packets do not all give the field of view keeps its image, without a jump at those packets.

- A corridor that crosses itself, or comes back on its way, holds what it covers twice (`at`, `along`); one across the
  antimeridian goes the short way.

- IFC: a map conversion is read in its CRS's `MapUnit`, else in the project's unit. Files in millimetres that give
  metres without saying so are still read as metres.

- 3D Tiles: a FLOAT32 property of more than 7 digits (an identifier, 12345678) is given as it is.

- `roof:shape=round` is drawn gabled, with its walls at both ends, not hipped.

- The wind through the streets is laid at the middle of its cells, half a cell off before.

- `flyTo` to the same center and zoom with another bearing or pitch turns the camera over 600 ms, as MapLibre falls back
  to an ease; it jumped.

- On the globe, a height is projected above its own ground, as the layers draw it: a marker, a label or `project` of a
  satellite 420 km up stood up to 12 pixels off its place away from the center of the view.

- The wind through the streets no longer blows into the walls: next to a building its speed is the mean of the cell's
  two faces', none through the wall.

- A WKT in Web Mercator around another meridian or with a false origin is no longer read as EPSG:3857, nor a "2SP
  Belgium" conic as a plain one.

- `map.report()`: the median of an even count is the mean of its two middle values, the 95th percentile the nearest
  rank; the causes it names, read from them, can change.

- A description's data given by URL (`map.load`, `map.setSpec`, `GeoMapOptions.layers`) is asked for with the page's
  rules: `setRequestHeaders` adds its headers and `setAllowedOrigins` refuses it; both were ignored. An error status
  reads `isard: <url>: HTTP <status>`, as every other request's.

- `map.setSpec`: a background taken out of the description goes back to the body's own color (black off the Earth), and
  a quality no longer given to `'high'`.

- In a projected view (Lambert-93, UTM…), dragging, turning around a point and settling on the relief keep the ground
  under the pointer; two projections seen from the same camera no longer share their tiles in view; models and 3D Tiles
  are stretched as the ground under them (4 % on a polar grid at 60° of latitude).

- `easeTo`, the arrow keys and models on a path cross the antimeridian the short way.
- `easeTo` and `flyTo` with a `duration` of 0 move the camera at once, as in MapLibre and as `fitBounds`, not at the
  next frame: `setCamera({ bearing })` called just after keeps the new center.

- `flyTo` from street level loads the tiles of its destination seen from above; the street-level eye goes as far north
  as the map and stays between -180° and 180°; `flyTo({ speed: 0 })` no longer flies for ever.

- On the Moon and Mars, the street-level flight and the box of a 3D Tiles tileset have the right size.

- The camera's grab and pivot no longer stop following the scene after a while. `dragPan: false` keeps the clicks, and
  the pinch of two fingers.

- Without relief, the camera settles on the 3D Tiles floor under its center before the map is idle: a quiet map stopped
  on the floor of coarser tiles and moved later.

- The `move` events and a custom layer's `frame.camera` give the camera drawn in the frame, a flight's step included,
  instead of the one of the frame before.

- `setTime` ignores an invalid `Date` and a number that is not finite: the map's time became `NaN` for every layer that
  follows it. A map created with one starts at the present time.

- A layer moved with its companions (a vector basemap's rasters and 3D buildings) keeps their order, and a layer moved
  under it goes under them too. `setVisible(false)` on a vector basemap's layer hides its style's rasters and its
  `buildings3d`.

- A canvas past the GPU's largest texture is drawn with a lower pixel ratio, and a frame the GPU cannot make is skipped
  and told, instead of stopping the page; a custom layer's canvas past it is refused with a message instead of drawn
  cut.

- A wrong argument (`map.windAt(fields, time, undefined)`, a flow without its fields) is an error the caller receives;
  the map stopped for good before.

- What the GPU refuses (Eye-Dome Lighting, splats, a viewshed, a network's halo) and a pick not read back are reported
  in the console, and not asked for again each frame.

- An error nobody caught in a decoding worker no longer leaves it running in no known state: another takes its place and
  the failed tiles are asked again.

- A map made without `assetsUrl` no longer moves the services' module another map set; the minimap loads its files from
  its map's `assetsUrl`.

- `map.report()` names the slowest server, and its mean request time no longer counts requests given up (it could be
  negative).

- WebXR: a session that cannot start is ended; `navigator.gpu.requestAdapter` is given back when several maps are made
  together.

- In Firefox with WebGPU, the globe, 3D Tiles, Gaussian splats and models are drawn. A WebGPU call that throws while
  `addTiles3d` runs is an error of that call, the engine staying usable.

- Search bar: coordinates typed are suggested without the service, the list closed stays closed, and a CRS object has no
  `[object Object]` label.

- `<isard-map>`: attributes and camera set while the map is made are applied; `ready` is renewed after a failure. Its
  events' listeners follow the DOM's rules for `once`, `signal` and null options.

- React: `hoverPicking`, `offset` and a popup's `height` taken away go back to their defaults.

- Python: a map shown again, or in a second view, gets the state its calls left it in (its layers as they are now,
  without those removed), its camera where the moves led without playing them again; a layer the page refuses is said
  over the map instead of leaving it blank. The calls made after `when_idle()` no longer wait for the map to be idle:
  give the function to call then (`m.when_idle().value(lambda _: …)`).

- QGIS: a WMTS's own parameters are kept, the categories have their colors, and features QGIS does not draw are left
  out. Viewer: a GeoJSON or TopoJSON in another CRS is framed and highlighted where it is drawn.

- The orthophotos past France's border (Mont Blanc's Italian side) are drawn as the coarser imagery rather than white
  areas: a tile the Géoplateforme pads with white counts as no tile.

- A raster or a relief source whose bounds cross the antimeridian (Fiji) is shown on both sides; a NITF image across it
  is drawn where it is. A COG that holds a pole is drawn up to it.

- GeoTIFF: samples differenced with `PREDICTOR=2` or `3` are read right in floating point, several bands included; a
  no-data value is found whatever its decimals (`-9999.9`, `-3.40282347e+38`); a fourth band is transparency only when
  the file says so (`ExtraSamples`), so that an orthophoto with near infrared is opaque.

- NITF: an image of a compression not read is left out with a warning, the file's other images drawn; masked images
  stored band after band are read; images zoomed out no longer darken beside transparent pixels; a file cut short shows
  the blocks it has, and an image of two bands its first one, not both mixed.

- `setTerrain` with a single source keeps to its `bounds`, `mask`, `mode` and `height`; overlapping polygons of a mask
  are joined.

- A tile refused (401, 403) is said once in the console, and asked again 30 s apart at most: a token renewed with
  `setRequestHeaders` brings it. A file that cannot be read, or a request the server does not understand (400), is said
  once and no longer asked again. A slow download of a file several
  tiles share is no longer cut after 10 seconds, and one that hangs no longer holds them for ever.

- The poles of an equirectangular source are asked again after a failure, and the former source's do not stay.

- Raster and vector tiles are no longer left unasked until the next gesture when the last answers all came between two
  frames, or all failed. A tile of 3D Tiles or a point cloud's chunk that failed during a move is asked again once the
  camera is still.

- A first raster layer on the ground with nothing to show no longer takes the place of the relief's ground.

- `wmtsGrid` reads the corners of EPSG:4258 and EPSG:4171 latitude first, as EPSG:4326's, and those of the UPS zones
  (EPSG:32661, 32761) northing first; a tile matrix set listing its axes `Y, X` (EuropeanETRS89_LAEAQuad) is placed
  northing first. Such services were asked for the wrong tiles.

- A WMTS service answering with an exception shows its message.

- URLs in tilesets, VPC and OGC API documents are resolved as a browser does (`//host`, `?query`, `..`).

- MGRS: `fromMgrs` refuses two groups of digits of unequal lengths, a square outside the band it names, the zones 32X,
  34X and 36X, and says the polar caps' (UPS) are not read; `toUtm` and `fromUtm` refuse a zone out of 1 to 60. The grid
  is drawn past the antimeridian, its northings to the edges of their zone, its lines south of the equator labelled by
  their square's kilometres.

- A CRS grid out of its area is empty, its labels in kilometres are rounded, and one whose application CRS throws fails
  (`ready` rejects) instead of drawing its points in degrees as metres.

- MapLibre styles: `in` seeks a missing value as "null" in a text (`["in", ["get", "class"], "motorway trunk"]` kept
  every feature without a class); `get` and `has` look into the object given as their second argument; a legacy function
  of `line-cap`, `line-join` or `line-dasharray` steps at its stops; a `text-font` given by zoom changes at each stop;
  an opacity whose expression gives nothing is 1; the last of the same keys of an object is the one read.

- A malformed style, sprite index or vector tile gives an error instead of stopping the map.

- Vector tiles: polygons whose rings turn the other way (a version 1 tile's) are drawn, their holes cut, and their trees
  planted.

- Vector tiles past zoom 19: roads, and every size and color a style makes follow the zoom, reach what the style says at
  zooms 20 and 22.

- Vector tiles of a source in another grid: the edges of the source's tiles are no longer drawn as outlines; in a polar
  grid, shapes across 180° are no longer stretched round the world, and a polygon round the pole covers it.

- Vector tiles over the relief: the streets under a camera close to the ground are drawn, as wide as their style says,
  and a still map no longer loads for good.

- `pickFeature` and the hover on a vector tile layer no longer name another feature when a tile is loaded or let go
  meanwhile; a fill drawn from a zoom is picked only at the zooms it is drawn at.

- A `layers` or `streets` function of `tiles.vectors()` or `labels()` that throws is reported in the console.

- Sprites of a style loaded again after a failure, by a later layer of the same `VectorTiles`, give their icons to its
  labels. An image added or replaced after the labels that name it shows, and labels given while the GPU was lost are
  drawn in the next engine.

- A street labelled many times over in the vector basemaps (rue de Rivoli): lines with the same text are joined before
  their texts are placed, at MapLibre's places, and texts are measured by their font's glyphs, so that names left out
  for want of room are back. A text along a line is placed only where it fits on both sides of its anchor. The
  application's symbol layers are drawn and placed over a basemap's.

- Labels: placed again when the map turns orthographic or changes its projection; at the center of a small polygon; on
  the middle of a line whatever its latitude; hidden behind the buildings as they should in a view through parallel
  rays.

- Glyphs: the first of each range is no longer lost in a font whose ranges name their font stack (the Géoplateforme's
  Source Sans Pro, whose space was too narrow); a faulty glyph no longer leaves its 255 neighbours blank; one at the
  edge of the atlas no longer has a thicker halo.

- The trees, street lamps and furniture of a vector basemap no longer hold the main thread while the map moves (44 ms a
  frame in the `trees` example). A tile of theirs whose download failed is told in the console and asked for again; a
  wood drawn by two style layers has its trees once.

- Lines of `addLines` draped on the relief (a CRS grid, range rings) no longer lose pieces on a still map, nor pieces
  passing beside the camera. A network's street or a flow's trail passing under the camera is cut there, no longer left
  out.

- Fills past the antimeridian are drawn on the flat map from the other side of it. Circles with a radius past 128 pixels
  no longer vanish when their center leaves the screen.

- Shapefile: depths under -999 m are kept (ESRI's no-data, the BD TOPO's -1000 m and -9999 alone are no altitude), and
  the hole of an island in a lake is cut in the island.

- KML: a line sharing a style without outline for polygons is no longer invisible. An empty point (WKB, GeoJSON) and a
  null row of a GeoArrow column are features without geometry, not points at 0, 0. Files nested thousands deep are an
  error.

- A feature's date (`time`) in text is read with slashes (`2020/03/07`), a signed year (`-000044-03-15`) and a zone
  without a colon (`+0200`), `GMT` or `z`; digits past four without a separator (`20200307`) are no year any more, nor
  an interval its first date.

- `followWfs`: a tile answered by something other than features (a server's error page) is asked again, and said once in
  the console.

- `addMilitarySymbols` and its `setData` no longer throw when the `sidc` expression gives no value for one feature, or a
  number: that feature has no symbol, a number is read as its text.

- Tactical graphics: the arrow's head is square to its last line whatever the bend, a line's label is at its middle on
  the ground, and a boundary's echelon is read from a letter code too (its twelfth character).

- Swipe: a click or a hover no longer finds a layer on the side where it is not shown, nor do effects reading the ids.

- Custom layers: more instances asked for than the attributes hold draws those held; a mistyped uniform type is an
  error; a texture updated from a negative position is refused.

- 3D Tiles: a tile's transform scales its geometric error, as the specification asks (a model in millimetres was refined
  to its leaves); a tile of several contents draws the first one isard reads; `viewerRequestVolume` is read; implicit
  tilings with binary subtrees load; a volume centered on the Earth's axis is refined.

- 3D Tiles: `scale`, `offset`, `normalized`, `default` and `noData` of `EXT_structural_metadata` are applied, and
  a composite's features keep their own properties and its tiles' splats are all
  drawn; a primitive's features take the properties of its own table.

- 3D Tiles with `geoid` are culled and refined where they are drawn; tilesets across the antimeridian are covered right.

- A 3D Tiles layer whose root tileset is not at its URL (404, 410, 204) says so in the console and asks for it again
  after a growing pause; a tileset behind a tile that has children is no longer asked for without end.

- 3D Tiles over a raster basemap with a small memory budget (a phone's 256 MB) settle: tiles were unloaded and asked
  again without end.

- Picking with two 3D Tiles layers finds a coarse tile one draws while its finer ones load. Past 16 million features in
  view, a click no longer answers with another feature.

- 3D Tiles whose `featureColor` throws, or answers for too few features, show again the features their dates hid once
  `time` is removed; many tiles crossing a date at every frame are each colored again in turn.

- glTF: `baseColorFactor` and the points' `COLOR_0` are linear, as the specification says: an untextured model was drawn
  too dark and too saturated. The built-in models keep their look. Mirrored nodes have their triangles wound back, and
  point colors above 1 no longer darken the whole cloud. A compressed texture's blocks from red to green are no longer
  flat.

- Damaged or crafted glTF, COLLADA, KTX2, TIFF, NITF, SQLite and 3D Tiles files, and malformed EPT or Potree
  hierarchies, give an error, where they could stop the application, never end or take all the memory.

- Models: a path with more points than times no longer shifts the others.

- Buildings: `roof:height` 0 is a flat roof; round outlines get their roof. The wind in the streets keeps open the
  courtyards of buildings whose rings turn the other way.

- Volumes: circles and corridors are in metres of the map's body; corridors keep their width at every latitude and
  through repeated points; `at` and `along` work across the antimeridian.

- Clipping volumes, lines of sight and a viewshed's relief work across the antimeridian. A line of sight is no longer
  answered as clear when the GPU's read failed.

- Night: the light under the open sky is even all round.

- A point cloud's CRS read from its WKT is its projected CRS's own code, never one of its parts nor its base CRS's (its
  metres were read as degrees): Lambert-93 is known by its name, another CRS without a code is to be given (`crs`).
  Compound CRSs, WKT2:2015's geographic CRSs and ESRI's WKT without codes are placed.

- Overseas LiDAR altitudes (Réunion 1989, Guadeloupe 1988…) are raised by their geoid.

- Files open over high ground, and large tiles are no longer missed near their corners. Points of nodes wider than a
  kilometre (EPT, Potree) stand where they should, tens of metres off before in the coarsest; a picked point's altitude
  and the colors by altitude follow the Earth's curvature.

- 16-bit colors look the same whatever the format; a Potree 2.0's colors by altitude span its points, not its cube.

- Eye-dome lighting (`edl: true`) and points sized by their spacing are right in an orthographic view.

- A point cloud's `files` that gives something else than files says which entry is wrong instead of showing nothing.

- A calibrated panorama's `heading` counts from true north, as documented (some 0.5° in Paris, 5.4° at Brest in
  Lambert-93). Panoramas whose file gives an EPSG `code` are placed in it, no longer always in Lambert-93, and the CC
  zones' altitudes (EPSG:3942 to 3950) are taken above the geoid.

- Panorama photos follow the ground as the relief loads, and a walk entered before the relief is there keeps the eye at
  the cameras. Panoramas removed while read no longer move the camera.

- A 360° photo is exactly `span` wide, centred on its heading, and downloaded once as the relief under
  it refines. A phone's photo stored on its side stands upright.

- KLV: a cut or altered packet no longer stops the page; packets are in the order of their times, past 26.5 hours too; a
  camera crosses the antimeridian the short way.

- NetCDF: a grid across the antimeridian is read in its order and place; `missing_value`, `_FillValue` and the format's
  default fill value are all read, and so are times since a date of digits alone (`days since 19700101`). GRIB2: the
  level of a surface without a value is 0, no longer a huge number.

- `windAt` answers on both sides of the antimeridian for a regional field, and gives the wind on a point beside a
  missing one, as the particles do.

- A flow layer's `setFields([])` clears its trails, and `setTime(undefined)` goes back to its first field's; a street
  wind given no style any more clears its trails.

- `isard-native` stops no longer at launch on iOS 27. It survives a decoder's panic and opens files over 32 MB; what a
  thread finishes, or still loads when the camera stops, is drawn without waiting for a gesture; a view tilted toward
  the horizon shows the buildings of its distant tiles; a drag ends with its own button only, and the keys follow the
  keyboard's layout. `--profile` waits for the map to load before its moves. On Metal, 3D Tiles are picked behind one
  another, and a window without a free image skips the frame instead of closing the application.

- `isard reproject` and `isard heights`: the CRS given (`--from`, `--crs`) is used for a GeoTIFF without its own; a
  no-data value is read as the samples' type; the output file is no longer emptied when its bands cannot be written; a
  GeoJSON's stale `bbox` is dropped, and a position the projection cannot hold is refused.

- `isard splat-tiles`: the model's frame is on the ellipsoid, splats are no longer mirrored at the largest offset,
  bounding boxes hold the whole splats, and each run writes the same bytes. `isard proj-check` counts a CRS that is not
  projected as a failure.
- `isard reproject`: a GeoTIFF in longitudes from 0° to 360° keeps its data west of Greenwich, one across 180° no longer
  comes out as a strip round the world (its longitudes go on past ±180°), and a `--resolution` larger than the image
  gives its mean, no longer an empty pixel. Beside a pole, each coarse pixel averages the source's under it, no longer
  those of a pixel up to 8 columns away. `isard heights`: a height that converts to the no-data value is moved to the
  value beside, no longer a hole.
- Vector tiles in another grid: a polygon most of the way round a pole keeps its holes (the ice in a polar sea, its
  islands), which were filled; a long side that bends one way then the other is followed too.
- `lineOfSight`, `addLineOfSight`: on the globe, the line's altitude in the profile and over an obstacle is that of the
  straight line in space (49 m lower at the middle of 50 km). Its length is measured by the scale at its middle latitude:
  a degree northwards from 45° N was 1 km too long. It no longer waits forever, a frame drawn at each call, where a
  coarse relief stays drawn near the sea's level, far under the relief's altitude.
- `surfaceAt`, `lineOfSight`, viewsheds: on the globe, what stands at a point far from the view's center is measured
  straight down its own vertical: 1000 km away, it was read 300 m aside. Until the relief is drawn, `surfaceAt` gives
  nothing rather than a height far under it; below the sea's level (the Dead Sea) too.
- `isard reproject`: to Web Mercator, a source in longitudes from 0° to 360° comes into the world's square, unless it
  crosses its edge.
- `surfaceAt`, `lineOfSight`: a height measured while tiles loaded is measured again once they are there; `surfaceAt`
  gave 0 on a roof. A line whose end has no relief loaded is answered once nothing loads, that end over the altitude 0,
  instead of being rejected after the timeout.
- The native application's map no longer says that it still loads once its last vector tile is drawn: the frame that
  uploaded it answered from before the upload, and nothing asked for another until the map moved.
- A GeoTIFF whose longitudes go on past ±180° (across the antimeridian, or from 0° to 360°), or a Web Mercator one past
  the world's edge, shows on both sides of the antimeridian: its part past 180° was missing. A tile that crosses the
  image's own edge still shows one side of it (the world's single tile at zoom 0).
- `elevationAt`, the labels and the models on the ground: on a slope, the altitude no longer jumps from an elevation tile
  to the next of the same level (some ten metres on a steep one): the neighbouring tile is read too, as MapLibre does.
  The `ln2` operator of MapLibre's expressions is read.
- `GeoMap.metersPerPixel` gives the map's scale over a relief too: measured between two points of a slope, it could be
  several times too large, which gave the scale bar and the steps of the CRS and MGRS grids now one value, now another.
- A CRS's or an MGRS grid is fitted again when the map is resized and once it has loaded, not only when it moves.
- The labels of a vector tile whose task failed are asked for again though the map stays still; natively, a panorama
  waiting for the relief under it is placed again at the end of its wait at the latest.
- An `orthographic` map draws the ground at the bottom of a view tilted past 70° and the top of the tall buildings seen
  close, both cut off; its lines and labels no longer show through the buildings standing close before them.
- A glTF texture is read past its edges as its sampler says (`wrapS`, `wrapT`: repeated by default, mirrored or
  clamped), on the models and the 3D Tiles; its last pixels were stretched over the rest of the face.
- In a browser, the GPU memory given back is freed at once: a removed layer's, an unloaded tile's, the canvas's targets
  when it is resized, the whole device when the map is destroyed. It waited for the garbage collector, which does not see
  its size. A custom layer's `color` and `depth` are those of the frame: do not keep them for the next one.
- `map.destroy()` ends the layers as `layer.remove()` does: a video stops, the street view gives back the container's
  wheel and keys, the memory of a model given as bytes is freed. `layer.removed` is then true.
- In a hidden tab, `setData` on lines, circles, fills, volumes and extrusions no longer adds GPU memory at each call: the
  last data is sent when the page is shown again. The layer's `features()` has it at once.
- `pickFeature`, `pick` and 'hoverfeature' answer with the feature that was under the point when they were asked, though
  `setData` or `removeTile` changed the data before the answer.
- A three.js layer with `renderer: 'webgl'` gives back its WebGL context when it is removed.
- What a `movestart`, `move`, `moveend` or `render` listener changes is drawn at once, a flight it starts goes on (a tour
  of `flyTo`), and `idle` comes after it. It waited for the next gesture. A `render` listener that sets data or the
  camera at each frame now keeps the map drawing, as with MapLibre.
- A listener added while its event is told waits for the next one: the `ready` of a layer added in an `idle` listener
  resolves once the layer is drawn.
- Two maps on a page each read the tiles of their COGs and NITF files with their own workers. The last map made read
  them for both; once it was removed (a minimap), the other decoded them on the main thread.
- `layer.ready` rejects when the GPU is lost and the browser gives no new device, where it never ended.
- Picking an element of an IFC model whose file was lost with its decoding worker rejects with the reason, where the
  element came without its properties.
- A map left flying over 3D Tiles made of external tilesets, or over the LiDAR HD, no longer holds every tile it read:
  past 65,536, those out of view longest are let go and read again when back. Such a tileset stopped refining at a
  million tiles.
- Military symbols whose fields change with each `setData` no longer fill the icon atlas: an image no point has any more
  is removed. An image replaced (`addImage`) or removed (`removeImage`) gives its place back once no label draws it.
- A worker that read a very large file is stopped once idle, and its memory freed; the next task starts another.
- A date in a JSON description (`time`, `sun: { date }`, a raster's `times`, a model's path) is read from its text:
  `GeoMap.create(element, JSON.parse(JSON.stringify(map.toSpec())))` opens at the same time, under the same sun.
- After `map.destroy()`, `setTime`, `getTime`, `play`, `setSun` and `setQuality` no longer throw a WebAssembly error,
  nor does a map destroyed by one of its own listeners; adding a layer throws `isard: the map was destroyed`.
- Python: a layer's id given where the layer is expected (`set_swipe(layers=…)`, `before=…`) raises `TypeError`.
- The street wind solved without the buildings of a tile that failed is solved again after a pause when the failure may
  pass (a server down); it kept its streets without them until the view moved.
- Over a summit, the valley below is drawn: the ground lower than the center by more than a quarter of the camera's
  distance was cut off. The ground's fog, a share of the far plane's distance, starts further away over high ground.
  On another body than the Earth, the floor of a canyon is drawn under an exaggerated relief too, and in an
  `orthographic` map the highest exaggerated ground.
- `gestures` changed in React or by `map.setSpec` is taken. An option of `<IsardMap>` written inline
  (an object in `gestures`) is no longer set again at each render, over the application's own `setGestures`.
- React: a layer's style or an option of the map that is refused (a color that is none), or a property set on a style
  layer the vector layer does not draw, is told by `onMapError`, else the console; it unmounted the whole application.
  It is told once, until the value or the error changes (a camera too), and the other props given with it are applied;
  new data and the new style that goes with it are taken together. `map.setSpec` applies them too and rejects with the
  refusal; the description before, given again, sets the map back.
- `setData`, or `setTile` on extrusions, with data a function of the style throws for leaves the former data drawn and
  the layer usable; one such tile of buildings kept the layer from being hidden, filtered or styled.
- `values` described with new `data` are kept (`<Layer>`, `map.setSpec`); they were lost when only the data changed.
- Hidden vector tiles and hidden labels ask for no tile as the camera moves, unless they mask a shown raster layer.
- A layer whose first style is refused is not left drawn, and a refused `setStyle` leaves the style as it was, in a
  hidden page too, where it was accepted and failed at the next frame. An error in what waits for a frame no longer
  stops that frame.
- A map made in a container not shown yet (`display: none`) no longer gives WebGPU errors until it is shown.
- `idle` and a layer's `ready` wait for a vector basemap, and any `VectorTiles`, to be there: its style, its sprites and
  its first tiles. They came before the first tile was asked for. Removed meanwhile, it holds them no longer.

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
  [data prepared before the map](https://ignf.github.io/isard/guide/prepare).

- The geoid overseas (#498): the IGN's grids of Guadeloupe (and La Désirade, Les Saintes, Marie-Galante), Saint-Martin,
  Saint-Barthélemy, Martinique, French Guiana, Réunion, Mayotte and Saint Pierre and Miquelon next to RAF20, each to
  the datum of the RGE ALTI's altitudes there: the IGN relief, the 3D Tiles and point clouds in altitudes and
  `map.geoidHeight` lifted onto the ellipsoid there too (-40 m in the Antilles, +3 to +7 m in Réunion), within 0.1 m
  of the full grids. Their coverage and accuracy in the guide's
  [French geoid](https://ignf.github.io/isard/guide/basemaps#the-french-geoid); `bun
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
  [A map in one object](https://ignf.github.io/isard/guide/map-description).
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
  [Concepts](https://ignf.github.io/isard/guide/concepts#adding-and-removing).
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
