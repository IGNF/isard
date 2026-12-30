# Markers, popups, controls

HTML elements placed over the map, moved after every frame (they follow the relief), hidden behind the camera and past
the globe's horizon. The wheel zooms the map over them. They are in `isard/ui`, written on the map's public API: an
application that imports none has none in its bundle.

## Markers

```ts
import { Marker, Popup } from 'isard/ui';

const marker = new Marker({ draggable: true, anchor: 'bottom' })
  .setLonLat([2.4246, 48.8457])
  .setPopup(new Popup().setHTML('<b>Here</b>'))
  .addTo(map);
marker.on('drag', ({ lonLat }) => console.log(lonLat));
```

Without `element`, a round pin anchored at its tip. `anchor` (`'center'`, `'top'`, `'bottom-left'`…) and `offset`
place the element; a dragged marker stays on the relief.

`height` (or `setHeight(height, base)`) raises a marker `height` metres above the ground, with a stem down to `base`
metres, what it stands on (a roof, a mesh: `map.surfaceAt`; the ground by default); its popup is raised with it.

## Popups

```ts
new Popup({ closeButton: true, closeOnClick: true, maxWidth: '280px', anchor: 'bottom', offset: [0, -10] })
  .setLonLat(lonLat)
  .setHTML('<p>…</p>') // or setText, setDOMContent
  .addTo(map);
```

## Panels

An element of the page standing in 3D at a position, `width` metres wide: a video, a web page, a sign, as the CSS3D
objects of three.js. It faces `heading` (degrees clockwise from north), leans back by `pitch`, its bottom edge
`height` metres above the ground:

```ts
import { Panel } from 'isard/ui';

const video = document.createElement('video');
video.src = 'camera.webm';
new Panel({ element: video, width: 40, heading: 180, height: 4 }).setLonLat([2.3431, 48.8861]).addTo(map);
```

It is placed after each frame by a CSS 3D transform from the camera: the element is not drawn by the GPU, so the scene
does not hide it; it is hidden when its position is behind the camera, and seen mirrored from behind. Its CSS size
is read once it is on the page (`resize()` reads it again). See [3D panels](../examples/panels).

## Controls

```ts
import { NavigationControl } from 'isard/ui';

map.addControl(new NavigationControl({ visualizePitch: true }), 'bottom-right');
```

Built in, besides the navigation and the attribution:

| Control | |
|---|---|
| `new ScaleControl({ maxWidth })` | a bar of a round length (1, 2 or 5 times a power of ten) at the centre of the map, hidden where the centre sees no ground |
| `new TimeControl({ range, speed, loop, format })` | the map's time, a button running or stopping its clock and a slider over its range ([Time](./time)) |
| `new SearchControl({ geocode, onSelect, placeholder, maxResults, crs })` | a search box: places suggested as the user types (the Géoplateforme's geocoding by default, `geoplateformeGeocode`, or your `geocode`), the map flying to the one picked; arrows, Enter and Escape in the list; two numbers typed: degrees, else coordinates in `crs` (Lambert-93 by default) |
| `new CoordinatesControl({ crs, label, decimals })` | the pointer's coordinates in a CRS (Lambert-93 by default), a click copying them ([Working in Lambert-93](./lambert93)) |
| `new MinimapControl({ basemap, zoomOffset, size, color })` | a flat map in the corner, a few levels out, following the map and outlining its view; a click takes the map there |

```ts
map.addControl(new SearchControl(), 'top-right');
map.addControl(new ScaleControl(), 'bottom-left');
map.addControl(new MinimapControl(), 'bottom-right');
```

See [Globe IGN](../examples/globe-ign). A control is any object with `onAdd(map)` returning an element and `onRemove(map)`. Controls stack from their corner
inward; the attribution is added by the map, with the credits of the basemap, hillshade and relief in use
(`attributionControl: false` to remove it, or `{ compact, customAttribution }`).

```ts
class TiltButton {
  onAdd(map) {
    const box = document.createElement('div');
    box.className = 'isard-ctrl-group';
    const button = box.appendChild(document.createElement('button'));
    button.textContent = '45°';
    button.onclick = () => map.easeTo({ pitch: map.getCamera().pitch ? 0 : 45 });
    return box;
  }
  onRemove() {}
}
```

An element of yours that follows a position is an object with `position(size)`, given to `map.attachOverlay(item,
element)`: called after every frame, it places the element with `map.project`, or in 3D with `map.localMatrix`.

```ts
const label = document.createElement('div');
const item = {
  position() {
    const [x, y] = map.project([2.3499, 48.853]) ?? [-1000, -1000];
    label.style.transform = `translate(${x}px, ${y}px)`;
  },
};

map.attachOverlay(item, label); // map.detachOverlay(item, label) takes it off
```

## Styling

Classes are prefixed `isard-` (`.isard-ctrl-group`, `.isard-marker`, `.isard-popup`…). Colors are custom properties
with defaults on the root, restyled on any element around the map: `--isard-ctrl-bg`, `--isard-ctrl-fg`,
`--isard-ctrl-active`, `--isard-popup-bg`, `--isard-marker-color`…
