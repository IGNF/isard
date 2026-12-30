<script setup lang="ts">
import { withBase } from 'vitepress';
import { computed } from 'vue';
import calls from '../../examples/calls.json';
import { ACTIONS, STEPS, type Who } from './example-calls.ts';

/** What an example does and where its data comes from, from `docs/examples/calls.json` (`bun run docs:calls`), in
 * words a reader who does not code follows: whether it needs another library than isard, then each function it
 * calls, step by step (who does what: isard in the page, a worker in the background, the graphics card), each step's
 * code under its words for the developers, then the services its data comes from */

interface Calls {
  api: string[];
  page: string[];
  workers: Record<string, string[]>;
  services: string[];
  libraries: { name: string; how: 'downloaded' | 'bundled' }[];
}

const props = defineProps<{ slug: string }>();

/** Who, for the developers: the code that does it (its crate, its file) */
const WHO: Record<Who, { name: string; code: string }> = {
  page: { name: 'isard', code: 'packages/typescript (TypeScript)' },
  engine: { name: 'isard engine', code: 'isard-bindings-engine + isard-map · isard_webgpu_bg.wasm' },
  gpu: { name: 'graphics card', code: 'isard-bindings-engine · WebGPU' },
  decoding: { name: 'in the background', code: 'decoder.worker.js' },
  'three.js': { name: 'three.js', code: 'three (included with the example)' },
};

/** How the other library's code comes: fetched by isard as the example needs it, or built into the example */
const HOW = {
  downloaded: 'loaded only when needed',
  bundled: 'included with the example',
};

const entry = computed(() => (calls as Record<string, Calls>)[props.slug]);
// The report last: it measures what the others do
const steps = computed(() =>
  [...(entry.value?.api ?? [])]
    .sort((a, b) => Number(a === 'report') - Number(b === 'report'))
    .map((f) => ({
      f,
      steps: STEPS[f] ?? [],
    })),
);
</script>

<template>
  <div v-if="entry" class="calls">
    <div class="deps">
      <span v-if="entry.libraries.length === 0" class="badge alone">✓ isard only: no other library</span>
      <span v-for="lib in entry.libraries" :key="lib.name" class="badge lib">
        Also uses {{ lib.name }} <small>({{ HOW[lib.how] }})</small>
      </span>
    </div>
    <div class="rows">
      <div v-for="{ f, steps: row } in steps" :key="f" class="row">
        <div class="box call">
          {{ ACTIONS[f] ?? f }}
          <code>{{ f }}</code>
        </div>
        <template v-for="([who, does, code], i) in row" :key="i">
          <div class="arrow" aria-hidden="true">→</div>
          <div class="box step" :class="who">
            <div class="who">{{ WHO[who].name }}</div>
            {{ does }}
            <code>{{ code ?? WHO[who].code }}</code>
          </div>
        </template>
      </div>
    </div>
    <div v-if="entry.services.length" class="services">
      <span class="title">Its data comes from</span>
      <span v-for="s in entry.services" :key="s" class="box service">{{ s }}</span>
    </div>
    <div class="note">
      Each line: what the example asks for, then who does it, step by step: isard in the page, its workers in the
      background (so that the map stays smooth), the graphics card. How it all fits:
      <a :href="withBase('/architecture')">architecture</a>.
    </div>
  </div>
</template>

<style scoped>
.calls {
  margin: 16px 0;
  padding: 14px 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
  font-size: 13px;
}
.deps {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 12px;
}
.badge {
  padding: 2px 10px;
  border-radius: 999px;
  font-weight: 600;
}
.badge.alone {
  color: var(--vp-c-green-1);
  background: var(--vp-c-green-soft);
}
.badge.lib {
  color: var(--vp-c-yellow-1);
  background: var(--vp-c-yellow-soft);
}
.badge small {
  font-weight: 400;
}
.rows {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
/* A call, then its steps: as wide as they need, wrapped on a narrow page */
.row {
  display: grid;
  grid-template-columns: minmax(130px, 1fr) auto repeat(3, minmax(0, 1.6fr) auto);
  align-items: stretch;
  gap: 6px;
}
.row > .arrow:last-child {
  display: none;
}
.services {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-top: 10px;
}
.who {
  color: var(--vp-c-text-2);
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}
.box.call {
  font-weight: 600;
}
.box.step.gpu {
  border-color: var(--vp-c-brand-soft);
}
.box.step.decoding {
  border-style: dashed;
}
.box.step.three\.js {
  border-color: var(--vp-c-yellow-1);
}
.title {
  color: var(--vp-c-text-2);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}
.box code {
  display: block;
  width: fit-content;
  margin-top: 2px;
  font-size: 11px;
  overflow-wrap: anywhere;
}
.box {
  padding: 4px 8px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 8px;
  background: var(--vp-c-bg);
}
.box.service {
  color: var(--vp-c-text-2);
}
.arrow {
  align-self: center;
  color: var(--vp-c-text-3);
  font-size: 18px;
}
.note {
  margin-top: 10px;
  color: var(--vp-c-text-3);
  font-size: 12px;
}
@media (max-width: 640px) {
  .row {
    grid-template-columns: 1fr;
  }
  .arrow {
    display: none;
  }
}
</style>
