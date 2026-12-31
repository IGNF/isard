# A web component

`isard/element` gives the map as an HTML element, `<isard-map>`: one element for every page and framework without a
binding of its own (a plain page, a CMS, Angular, Vue, Svelte). React keeps its components ([React](../react/)), which
also give the layers, hooks and sources.

```ts
import { defineIsardMap } from 'isard/element';

defineIsardMap(); // registers <isard-map> (or another tag: defineIsardMap('ign-map'))
```

```html
<isard-map center="2.3499,48.853" zoom="15" pitch="45" basemap="ign-plan-grey" terrain="ign" style="height: 480px">
</isard-map>
```

The element is a block (give it a height). Its map is created once it is in the page and destroyed once it leaves it,
not when it only moves within it.

## Attributes

| Attribute | Option | |
| --- | --- | --- |
| `center` | `center` | `"lon,lat"` |
| `zoom`, `pitch`, `bearing` | the camera | numbers; changed, the camera moves there |
| `min-zoom`, `max-zoom`, `max-pitch` | `minZoom`, `maxZoom`, `maxPitch` | numbers |
| `basemap`, `hillshade` | `basemap`, `hillshade` | a basemap's name, an opacity |
| `terrain` | `terrain` | present or `"true"`: on; `"false"`: off; or a model's name (`"ign"`) |
| `background` | `background` | a CSS color, behind the map |
| `projection`, `quality` | `projection`, `quality` | |
| `target-frame-rate` | `targetFrameRate` | a number; absent: the display's rate |
| `preset` | `preset` | read at creation |

Changed after the map is created, an attribute applies at once as the map's setters do (`setTerrain`,
`setProjection`…). What an attribute cannot say (`sun`, `atmosphere`, the URLs of the engine) goes in `options`, set
before the element is in the page; the attributes win over it.

## Properties

- `map`: the `GeoMap`, once created: its whole API (layers, `flyTo`, the clipping volume…)
- `ready`: a promise of the map, rejected if its creation fails
- `camera`: the camera; set, it moves the map there
- `options`: the options of the map's creation (`GeoMapOptions`)

## Events

The map's events are DOM events, `isard-<event>`, their `detail` the map's event: `isard-movestart`, `isard-move`,
`isard-moveend`, `isard-click`, `isard-hover`, `isard-hoverfeature`, `isard-render`, `isard-idle`, `isard-resize`,
`isard-quality`, `isard-gpulost`, `isard-leave`, `isard-clipvolume`, `isard-time`; and `isard-load` (the
map) and `isard-error`: a map that could not be created (`preventDefault()` keeps it from the console), then the map's
[`error` event](./events#errors), with the same `detail` in both cases, `{ error, message, layer, id, source, url }`;
the element's `map` is undefined when the map itself failed. The map listens to an event only once the page listens to
it: `isard-hoverfeature` picks at each move of the pointer.

```ts
const element = document.querySelector('isard-map');

element?.addEventListener('isard-load', ({ detail: map }) => {
  map.load({ type: 'circles', data: '/stations.geojson', color: '#e8590c' }); // the GeoJSON file downloaded first
});
element?.addEventListener('isard-moveend', ({ detail: camera }) => console.log(camera.zoom));
```

## In Angular

A component that knows the element (`CUSTOM_ELEMENTS_SCHEMA`), `defineIsardMap()` called once (in `main.ts`):

```ts
import { Component, CUSTOM_ELEMENTS_SCHEMA, ElementRef, ViewChild } from '@angular/core';
import type { IsardMapElement } from 'isard/element';

@Component({
  selector: 'app-map',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <isard-map #map [attr.center]="center" [attr.zoom]="zoom" basemap="ign-plan-grey" style="height: 480px"
      (isard-load)="loaded()" (isard-moveend)="moved($event)"></isard-map>
  `,
})
export class MapComponent {
  @ViewChild('map') element?: ElementRef<IsardMapElement>;
  center = '2.3499,48.853';
  zoom = 15;

  loaded() {
    this.element?.nativeElement.map?.load({ type: 'circles', data: '/stations.geojson' });
  }

  moved(event: Event) {
    if (event instanceof CustomEvent) console.log(event.detail.zoom);
  }
}
```

## In Vue

Vue told the element is not its own (`compilerOptions.isCustomElement`, in `vite.config.ts`):

```ts
vue({ template: { compilerOptions: { isCustomElement: (tag) => tag === 'isard-map' } } });
```

```vue
<script setup lang="ts">
import { defineIsardMap } from 'isard/element';
import type { GeoMap } from 'isard';

defineIsardMap();

const loaded = ({ detail: map }: CustomEvent<GeoMap>) => map.load({ type: 'circles', data: '/stations.geojson' });
</script>

<template>
  <isard-map center="2.3499,48.853" zoom="15" style="height: 480px" @isard-load="loaded" />
</template>
```

Every example shows its web component version, in its Web component tabs: its page with `<isard-map>`, and its
script ([Examples](../examples/)).
