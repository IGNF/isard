# NITF images

Briançon in two NITF 2.1 files (STANAG 4545). Each image is placed by its corners as a raster layer (`map.addNitf`)
and reprojected as a WMTS in another grid is.

- **A CADRG-like frame of PLAN IGN**: vector quantization, its RPF sections found through `RPFHDR`, 6 × 6 subframes of
  12-bit codes into 4 × 4 kernels into 216 colors. It was made from PLAN IGN's tiles: it is laid out as CADRG lays its
  frames, but it is not an NGA product.
- **IGN's ortho in JPEG blocks**.

Each file is read whole, and its blocks are decoded in the map's workers; coarser levels are drawn from them. See
[NITF, CADRG and CIB](../layers/rasters#nitf-cadrg-and-cib).

<LiveExample slug="nitf" react height="520px" />

<ExampleCalls slug="nitf" />

::: code-group

<<< @/../examples/nitf/main.ts [TypeScript]

<<< @/../examples/react/nitf/main.tsx [React]

<<< @/../examples/python/nitf.py [Python]

<<< @/../examples/react-native/nitf/main.tsx [React Native]

<<< @/../examples/element/nitf/index.html [Web component]

<<< @/../examples/element/nitf/main.ts [Web component (script)]

<<< @/../examples/shared/nitf.ts [Shared]

:::
