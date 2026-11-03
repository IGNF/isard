/** A scene of Gaussian splats in 3D Tiles: a grain elevator in Victoria (Australia) and the field around it */

/** The sample of the 3DGS plugin of 3d-tiles-renderer (William Liu, Apache-2.0): 2.8 million splats in 7 levels of
 * detail, glTF `KHR_gaussian_splatting` compressed in SPZ */
export const TILESET =
  'https://raw.githubusercontent.com/WilliamLiu-1997/3D-Tiles-RendererJS-3DGS-Plugin/main/data/Elevator-3dtiles/tileset.json';

export const ATTRIBUTION = 'Splats: 3D-Tiles-RendererJS-3DGS-Plugin (William Liu, Apache-2.0)';

/** The elevator from the south, the field around it */
export const CAMERA = { center: [147.16508, -38.38916] as [number, number], zoom: 19.3, pitch: 62, bearing: 20 };
