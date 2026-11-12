<script setup lang="ts">
import { withBase } from 'vitepress';
import { computed, ref } from 'vue';
import { data } from '../../examples/gallery.data.ts';
import { openInStackBlitz, type StackBlitzVersion } from './stackblitz.ts';

/**
 * A live example, its page in a frame: the map runs in its own document, as an application would; its thumbnail shown
 * until the frame has drawn. Below it, its other versions opened live (Python in the sandbox), and the ones StackBlitz
 * runs
 */
const props = defineProps<{ slug: string; height?: string }>();

const example = computed(() => data.examples.find((e) => e.slug === props.slug));
const thumb = computed(() => (example.value?.thumb ? withBase(`/thumbs/${props.slug}.webp`) : undefined));

/** The versions with a live page, and where */
const live = computed(() =>
  [
    ['Full page', 'TypeScript', ''],
    ['React', 'React', 'react/'],
    ['Web component', 'Web component', 'element/'],
    ['React Native', 'React Native', 'react-native/'],
  ]
    .filter(([, version]) => example.value?.versions.some((v) => v === version) ?? version === 'TypeScript')
    .map(([label, , prefix]) => ({ label, href: withBase(`/live/${prefix}${props.slug}/`) })),
);
/** Its Python version, run in the browser by the sandbox (Pyodide) */
const python = computed(() =>
  example.value?.versions.includes('Python') ? withBase(`/sandbox#example=${props.slug}&version=python`) : undefined,
);

const STACKBLITZ: [StackBlitzVersion, string][] = [
  ['typescript', 'TypeScript'],
  ['react', 'React'],
  ['element', 'Web component'],
];
const runnable = computed(() => STACKBLITZ.filter(([v]) => example.value?.stackblitz.includes(v)));
const failed = ref('');

const open = (version: StackBlitzVersion) => {
  failed.value = '';
  openInStackBlitz(props.slug, version).catch((error: unknown) => {
    failed.value = error instanceof Error ? error.message : String(error);
  });
};
</script>

<template>
  <div class="example">
    <iframe
      :src="withBase(`/live/${slug}/`)"
      :style="{ height: height ?? '480px', backgroundImage: thumb ? `url(${thumb})` : undefined }"
      loading="lazy"
      allow="fullscreen; xr-spatial-tracking"
      :title="example?.title ?? slug"
    />
    <div class="bar">
      <span class="links">
        <a v-for="link in live" :key="link.href" :href="link.href" target="_blank" rel="noopener">{{ link.label }} ↗</a>
        <a v-if="python" :href="python" target="_blank" rel="noopener" title="Run in the browser (Pyodide)">Python ↗</a>
      </span>
      <a v-if="example?.versions.includes('TypeScript')" class="sandbox" :href="withBase(`/sandbox#example=${slug}`)">
        Edit here
      </a>
      <span v-if="runnable.length > 0" class="stackblitz">
        <span class="label">Edit in StackBlitz:</span>
        <button v-for="[version, label] in runnable" :key="version" type="button" @click="open(version)">
          {{ label }}
        </button>
      </span>
    </div>
    <p v-if="failed" class="failed">{{ failed }}</p>
  </div>
</template>

<style scoped>
.example {
  margin: 16px 0;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  overflow: hidden;
}
iframe {
  display: block;
  width: 100%;
  border: 0;
  /* The thumbnail until the map draws over it */
  background: #f2f2f0 center / cover no-repeat;
}
.bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 20px;
  justify-content: space-between;
  padding: 8px 12px;
  border-top: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  font-size: 13px;
}
.links,
.stackblitz {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
  align-items: center;
}
.links a {
  text-decoration: none;
}
.sandbox {
  margin-left: auto;
  padding: 1px 10px;
  border-radius: 999px;
  background: var(--vp-c-brand-1);
  color: var(--vp-c-white);
  font-weight: 600;
  text-decoration: none;
}
.label {
  color: var(--vp-c-text-2);
}
.stackblitz button {
  padding: 1px 10px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  color: var(--vp-c-brand-1);
}
.stackblitz button:hover {
  border-color: var(--vp-c-brand-1);
}
.failed {
  margin: 0;
  padding: 6px 12px;
  color: var(--vp-c-danger-1);
  font-size: 13px;
}
</style>
