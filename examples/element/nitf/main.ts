/**
 * NITF images (#267): a CADRG-like frame of PLAN IGN (vector quantization) placed by its corners as a raster layer
 * (`map.addNitf`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { FILES, IGN } from '../../shared/nitf.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

await map.addNitf({ url: FILES.cadrg, attribution: IGN });
