<script setup lang="ts">
import { withBase } from 'vitepress';
import { ref } from 'vue';

/** The home page's stacks: the same map from wherever one works, a few lines each, a tab each */
const STACKS = [
  {
    name: 'TypeScript',
    install: 'npm install isard',
    guide: '/guide/getting-started',
    code: `import { GeoMap } from 'isard';

const map = await GeoMap.create(container, {
  center: [2.35, 48.85], zoom: 15, pitch: 60,
});
map.addCircles({ data: stops, color: '#e8590c', radius: 6 });`,
  },
  {
    name: 'React',
    install: 'npm install isard',
    guide: '/react/',
    code: `import { IsardMap, Layer } from 'isard/react';

<IsardMap center={[2.35, 48.85]} zoom={15} pitch={60}>
  <Layer type="circles" data={stops} color="#e8590c" radius={6} />
</IsardMap>`,
  },
  {
    name: 'Web component',
    install: 'npm install isard',
    guide: '/guide/web-component',
    code: `<isard-map center="2.35,48.85" zoom="15" pitch="60" style="height: 480px"></isard-map>

<script type="module">
  import { defineIsardMap } from 'isard/element';

  defineIsardMap();
  const map = await document.querySelector('isard-map').ready;
  map.addCircles({ data: stops, color: '#e8590c', radius: 6 });
<\/script>`,
  },
  {
    name: 'Python',
    install: 'pip install isard-map',
    guide: '/python/',
    code: `from isard_map import Map

m = Map(center=(2.35, 48.85), zoom=15, pitch=60)
m.add_circles(stops_gdf, color="#e8590c", radius=6)
m`,
  },
  {
    name: 'React Native',
    install: 'npm install isard-react-native react-native-webview',
    guide: '/mobile/react-native/',
    code: `import { IsardMapView } from 'isard-react-native';

<IsardMapView
  options={{ center: [2.35, 48.85], zoom: 15, pitch: 60 }}
  layers={[{ id: 'stops', type: 'circles', data: stops, color: '#e8590c' }]}
/>`,
  },
  {
    name: 'QGIS',
    install: 'bun run qgis:package',
    guide: '/guide/qgis',
    code: `Plugins › Install from ZIP › isard_viewer.zip
then isard 3D view in the toolbar:
your canvas and its layers in 3D, the camera in sync`,
  },
];
const current = ref(0);

/** Arrow keys move along the tabs, as a tab list does */
const move = (step: number) => {
  current.value = (current.value + step + STACKS.length) % STACKS.length;
  document.getElementById(`stack-tab-${current.value}`)?.focus();
};
</script>

<template>
  <section class="stacks" aria-labelledby="stacks-title">
    <div class="text">
      <h2 id="stacks-title">One engine, where you work</h2>
      <p>
        A page, any framework through a web component, a React app, a notebook, a phone, QGIS: the same map, the same
        layers, the IGN's data at hand.
      </p>
    </div>
    <div class="panel">
      <div class="tabs" role="tablist" aria-label="Where you work" @keydown.right.prevent="move(1)" @keydown.left.prevent="move(-1)">
        <button
          v-for="(stack, i) in STACKS"
          :id="`stack-tab-${i}`"
          :key="stack.name"
          role="tab"
          :aria-selected="current === i"
          :aria-controls="`stack-panel-${i}`"
          :tabindex="current === i ? 0 : -1"
          @click="current = i"
        >
          {{ stack.name }}
        </button>
      </div>
      <div
        v-for="(stack, i) in STACKS"
        v-show="current === i"
        :id="`stack-panel-${i}`"
        :key="stack.name"
        role="tabpanel"
        :aria-labelledby="`stack-tab-${i}`"
      >
        <pre><code>{{ stack.code }}</code></pre>
        <div class="foot">
          <code class="install">{{ stack.install }}</code>
          <a :href="withBase(stack.guide)">The {{ stack.name }} guide</a>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.stacks {
  max-width: 1280px;
  margin: 0 auto;
  padding: 80px 24px 64px;
  display: grid;
  grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);
  gap: 48px;
  align-items: start;
}
h2 {
  margin: 0;
  padding: 0;
  border: 0;
  font-family: 'Archivo', var(--vp-font-family-base);
  font-stretch: 125%;
  font-weight: 700;
  font-size: clamp(28px, 3.6vw, 44px);
  line-height: 1.08;
  letter-spacing: -0.01em;
  color: var(--vp-c-text-1);
}
.text p {
  margin: 16px 0 0;
  max-width: 440px;
  font-size: 17px;
  line-height: 1.6;
  color: var(--vp-c-text-2);
}
.panel {
  border: 1px solid var(--vp-c-divider);
  border-radius: 10px;
  background: var(--vp-c-bg-soft);
  overflow: hidden;
}
/* The tabs along a hypsometric line: the selected one takes the color of its height */
.tabs {
  display: flex;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--vp-c-divider);
}
.tabs button {
  padding: 12px 16px;
  font-size: 14px;
  font-weight: 600;
  color: var(--vp-c-text-2);
  border-bottom: 3px solid transparent;
  margin-bottom: -1px;
}
.tabs button[aria-selected='true'] {
  color: var(--vp-c-text-1);
  border-image: linear-gradient(90deg, #1a9850, #fdae61, #d7301f) 1;
  border-bottom-width: 3px;
  border-bottom-style: solid;
}
.tabs button:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: -2px;
}
pre {
  margin: 0;
  padding: 22px 20px;
  overflow-x: auto;
  font-family: var(--vp-font-family-mono);
  font-size: 14px;
  line-height: 1.65;
  color: var(--vp-c-text-1);
  white-space: pre;
}
.foot {
  display: flex;
  flex-wrap: wrap;
  gap: 12px 20px;
  align-items: center;
  justify-content: space-between;
  padding: 12px 20px 16px;
  border-top: 1px solid var(--vp-c-divider);
  font-size: 14px;
}
.install {
  font-family: var(--vp-font-family-mono);
  color: var(--vp-c-text-2);
}
.foot a {
  font-weight: 600;
  color: var(--vp-c-brand-1);
  text-decoration: none;
}
@media (max-width: 900px) {
  .stacks {
    grid-template-columns: 1fr;
    gap: 28px;
    padding: 56px 20px 72px;
  }
}
</style>
