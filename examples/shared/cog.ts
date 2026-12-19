/** Cloud-Optimized GeoTIFFs over the Mont Blanc: an image of Sentinel-2 and the Copernicus DEM, read as they are */
import type { RasterOptions } from 'isard';

/** Sentinel-2 in true colors, 8 August 2025: a COG of 10 m pixels in UTM 31N (110 km a side, 330 MB, overviews) */
export const SENTINEL =
  'https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/31/T/GL/2025/8/S2A_31TGL_20250808_0_L2A/TCI.tif';

/** The Copernicus DEM (GLO-30): a COG of floats, a degree of longitudes and latitudes a side, 1″ a pixel (~30 m) */
export const DEM = 'https://opentopography.s3.sdsc.edu/raster/COP30/COP30_hh/Copernicus_DSM_10_N45_00_E006_00_DEM.tif';

const ATTRIBUTION =
  'Copernicus Sentinel-2 data 2025 (ESA); Copernicus DEM GLO-30 (ESA, Airbus), <a href="https://opentopography.org">OpenTopography</a>';

/** The two layers to show over the relief: the image, or the DEM's altitudes colored by a ramp */
export const LAYERS: { name: string; raster: RasterOptions }[] = [
  { name: 'Sentinel-2', raster: { url: SENTINEL, attribution: ATTRIBUTION } },
  {
    name: 'Altitudes',
    raster: {
      url: DEM,
      ramp: [
        [400, '#2f6b3a'],
        [1200, '#9fb86b'],
        [2000, '#d9c58b'],
        [2800, '#a5826a'],
        [3600, '#f2f2f2'],
        [4800, '#ffffff'],
      ],
      opacity: 0.9,
      attribution: ATTRIBUTION,
    },
  },
];

/** The Mont Blanc from the north, over the valley of Chamonix: Courmayeur beyond, Les Houches below */
export const CAMERA = { center: [6.865, 45.84] as [number, number], zoom: 11.3, pitch: 62, bearing: 200 };

/**
 * The visual tests' view (`#small`): two small COGs made by scripts/test/visual-cog-data.py, a synthetic relief in
 * longitudes and latitudes (deflate) and its colored hillshade in UTM 31N (JPEG), both tiled with overviews, served
 * by the tests' server next to the examples
 */
export const SMALL = {
  camera: { center: [6.88, 45.84] as [number, number], zoom: 11.2, pitch: 55, bearing: 200 },
  dem: '/data/cog-small-dem.tif',
  image: '/data/cog-small-rgb.tif',
};
