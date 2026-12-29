# A GeoPackage

Briançon carried in one GeoPackage file (OGC 12-128, the files of the DGIWG profile), a SQLite database read in place
by range requests.

- **Tile table**: PLAN IGN in the Géoplateforme's Lambert-93 tile matrix set, drawn as a raster layer
  (`map.addGeoPackage`) and reprojected from its grid as a WMTS's is.
- **Feature table**: the forts, stored in Lambert-93, read as GeoJSON in longitudes and latitudes
  (`openGeoPackage(url).features`) and drawn with the feature layers. Their positions are approximate. Their properties
  are the table's columns, named exactly as the file writes them: this file's `name` is `p.name`, a column `NOM` would
  be `p.NOM`.

Beyond the file's area, OpenStreetMap's basemap. See [GeoPackage](../layers/rasters#geopackage).

<LiveExample slug="geopackage" height="520px" />

<ExampleCalls slug="geopackage" />

::: code-group

<<< @/../examples/geopackage/main.ts [TypeScript]

<<< @/../examples/react/geopackage/main.tsx [React]

<<< @/../examples/python/geopackage.py [Python]

<<< @/../examples/element/geopackage/index.html [Web component]

<<< @/../examples/element/geopackage/main.ts [Web component (script)]

<<< @/../examples/shared/geopackage.ts [Shared]

:::
