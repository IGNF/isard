# Cloud-Optimized GeoTIFF

The Mont Blanc from two Cloud-Optimized GeoTIFFs read as they are, from their buckets, without a tile server:

- **An image of Sentinel-2** in true colors (8 August 2025, its visual product): 10 m pixels in UTM 31N, 110 km a
  side, 330 MB with its overviews. The raster reads its head, then the tiles of the overview of each Mercator tile's
  pixel size by range requests, decoded and reprojected in the map's workers.
- **The Copernicus DEM** (GLO-30): floats in longitudes and latitudes, a degree a side, about 30 m. It is the relief
  (`terrain: { url }`), and the button Altitudes shows its values as a raster colored by a `ramp`.

See [Cloud-Optimized GeoTIFF](../layers/rasters#cloud-optimized-geotiff).

<LiveExample slug="cog" react height="560px" />

<ExampleCalls slug="cog" />

::: code-group

<<< @/../examples/cog/main.ts [TypeScript]

<<< @/../examples/react/cog/main.tsx [React]

<<< @/../examples/python/cog.py [Python]

<<< @/../examples/react-native/cog/main.tsx [React Native]

<<< @/../examples/shared/cog.ts [shared/cog.ts]

<<< @/../examples/element/cog/index.html [Web component]

<<< @/../examples/element/cog/main.ts [Web component (script)]

:::
