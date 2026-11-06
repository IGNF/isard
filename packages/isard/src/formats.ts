/**
 * `isard/formats`: KML, GPX and TopoJSON read into GeoJSON feature collections, for the feature layers; COLLADA models
 * (BIM and CAD exports) into glTF binaries, and IFC models (BIM) into a glTF binary per storey with their elements, for
 * the model layers.
 *
 * ```ts
 * import { loadCollada, parseGpx } from 'isard/formats';
 * map.addLines({ data: parseGpx(await (await fetch('track.gpx')).text()), color: '#0057b8' });
 * map.addModels({ data: await loadCollada('building.dae'), instances: [{ lonLat: [4.2165, 44.844] }] });
 * ```
 */

export { type ColladaImages, colladaImages, loadCollada, parseCollada } from './data/collada.ts';
export { parseGpx } from './data/gpx.ts';
export {
  type IfcElement,
  type IfcModel,
  type IfcOptions,
  type IfcPlace,
  type IfcProperties,
  type IfcStorey,
  loadIfc,
  WEB_IFC,
} from './data/ifc.ts';
export { type KlvFrame, klvCamera, klvCameraAt, parseKlv } from './data/klv.ts';
export { parseKml } from './data/kml.ts';
export { parseTopoJson, type TopoGeometry, type Topology } from './data/topojson.ts';
