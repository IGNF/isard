/**
 * An EPT point cloud: the USGS's LiDAR of Los Angeles (2016, 75 billion points, 3DEP, public domain), an Entwine Point
 * Tile read by its `ept.json`: its octree's hierarchy files loaded as the camera reaches them, each node's LAZ file
 * decoded in the workers, as a COPC file's chunks are. Downtown, colored by class (the ground brown, the rest grey).
 */
import { GeoMap } from 'isard';
import { EPT_CAMERA, EPT_URL } from '../shared/ept.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...EPT_CAMERA, projection: 'mercator' });

map.addPointCloud({ url: EPT_URL, colorBy: 'classification', edl: true, pointBudget: 2_000_000 });
