/** Travel times on hover, as a web component: `<isard-map>` in the page (index.html), its simple options as attributes,
 * the map awaited from it (`ready`); what is drawn on it is the TypeScript version's scene.ts */
import { defineIsardMap } from 'isard/element';
import { show } from '../../network/scene.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

await show(map);
