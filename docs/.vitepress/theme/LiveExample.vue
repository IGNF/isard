<script setup lang="ts">
import { withBase } from 'vitepress';

/** A live example, its page in a frame: the map runs in its own document, as an application would; `react`: its other
 * versions linked too, React's (`react/<slug>`) and the web component's (`element/<slug>`) */
defineProps<{ slug: string; height?: string; react?: boolean }>();
</script>

<template>
  <div class="example">
    <iframe :src="withBase(`/live/${slug}/`)" :style="{ height: height ?? '480px' }" loading="lazy" allow="fullscreen" />
    <div class="open">
      <a :href="withBase(`/live/${slug}/`)" target="_blank" rel="noopener">Open full page ↗</a>
      <a v-if="react" :href="withBase(`/live/react/${slug}/`)" target="_blank" rel="noopener">React version ↗</a>
      <a v-if="react" :href="withBase(`/live/element/${slug}/`)" target="_blank" rel="noopener">Web component ↗</a>
    </div>
  </div>
</template>

<style scoped>
.example {
  position: relative;
  margin: 16px 0;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  overflow: hidden;
}
iframe {
  display: block;
  width: 100%;
  border: 0;
  background: #f2f2f0;
}
.open {
  position: absolute;
  right: 10px;
  bottom: 10px;
  display: flex;
  gap: 12px;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--vp-c-bg);
  font-size: 13px;
  text-decoration: none;
  box-shadow: 0 1px 6px rgb(0 0 0 / 0.15);
}
.open a {
  text-decoration: none;
}
</style>
