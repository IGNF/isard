<script setup lang="ts">
import { withBase } from 'vitepress';
import { computed, onMounted, ref, watch } from 'vue';
import { CATEGORIES } from '../../examples/catalog.ts';
import { data, type GalleryExample } from '../../examples/gallery.data.ts';

/**
 * The examples' gallery: a card each (its thumbnail, what it shows, the languages it is written in), grouped by
 * category; a search over their titles, descriptions, tags, the functions they call and the services they read, and a
 * category to keep, both kept in the address (`?q=`, `?category=`) to be shared
 */
const query = ref('');
const category = ref('');

const words = (example: GalleryExample) =>
  [example.title, example.description, example.category, ...(example.tags ?? []), ...example.api, ...example.services]
    .join(' ')
    .toLowerCase();

const found = computed(() => {
  const terms = query.value.toLowerCase().split(/\s+/).filter(Boolean);

  return data.examples.filter(
    (example) =>
      (!category.value || example.category === category.value) && terms.every((term) => words(example).includes(term)),
  );
});

/** The groups shown, in the categories' order, the empty ones left out */
const groups = computed(() =>
  CATEGORIES.map((name) => ({ name, examples: found.value.filter((e) => e.category === name) })).filter(
    (group) => group.examples.length > 0,
  ),
);

const counts = computed(() =>
  Object.fromEntries(CATEGORIES.map((name) => [name, data.examples.filter((e) => e.category === name).length])),
);

/** A description's code spans as code, the rest as text */
const pieces = (text: string) => text.split(/(`[^`]+`)/).filter(Boolean);

/** The short names of the languages on a card */
const SHORT: Record<string, string> = {
  TypeScript: 'TS',
  React: 'React',
  Python: 'Python',
  'React Native': 'RN',
  'Web component': 'WC',
};

onMounted(() => {
  const params = new URLSearchParams(location.search);

  query.value = params.get('q') ?? '';
  category.value = params.get('category') ?? '';
  watch([query, category], ([q, c]) => {
    const next = new URLSearchParams();

    if (q) next.set('q', q);
    if (c) next.set('category', c);

    const search = next.toString();

    history.replaceState(history.state, '', `${location.pathname}${search ? `?${search}` : ''}`);
  });
});
</script>

<template>
  <div class="gallery">
    <div class="tools">
      <input
        v-model="query"
        type="search"
        class="search"
        :placeholder="`Search ${data.examples.length} examples: a place, a format, a function…`"
        aria-label="Search the examples"
      />
      <div class="chips" role="group" aria-label="Category">
        <button type="button" :class="{ on: !category }" @click="category = ''">All</button>
        <button
          v-for="name in CATEGORIES"
          :key="name"
          type="button"
          :class="{ on: category === name }"
          @click="category = category === name ? '' : name"
        >
          {{ name }} <span class="count">{{ counts[name] }}</span>
        </button>
      </div>
    </div>

    <p v-if="found.length === 0" class="none">No example matches. Try fewer words, or another category.</p>

    <section v-for="group in groups" :key="group.name">
      <h2 :id="group.name.toLowerCase().replace(/\W+/g, '-')">{{ group.name }}</h2>
      <ul class="cards">
        <li v-for="example in group.examples" :key="example.slug">
          <a :href="withBase(`/examples/${example.slug}`)" class="card">
            <span class="picture">
              <img
                v-if="example.thumb"
                :src="withBase(`/thumbs/${example.slug}.webp`)"
                :alt="''"
                loading="lazy"
                width="320"
                height="200"
              />
              <span v-else class="placeholder">{{ example.title }}</span>
              <span v-if="example.isNew" class="badge">New</span>
            </span>
            <span class="text">
              <strong>{{ example.title }}</strong>
              <span class="description">
                <template v-for="(piece, i) in pieces(example.description)" :key="i">
                  <code v-if="piece.startsWith('`')">{{ piece.slice(1, -1) }}</code>
                  <template v-else>{{ piece }}</template>
                </template>
              </span>
              <span class="versions" :aria-label="`Written in ${example.versions.join(', ')}`">
                <span v-for="v in example.versions" :key="v">{{ SHORT[v] }}</span>
              </span>
            </span>
          </a>
        </li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.tools {
  position: sticky;
  top: var(--vp-nav-height);
  z-index: 2;
  margin: 0 -8px 8px;
  padding: 12px 8px;
  background: var(--vp-c-bg);
}
.search {
  width: 100%;
  padding: 10px 14px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 10px;
  background: var(--vp-c-bg-soft);
  font-size: 15px;
}
.search:focus {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: -1px;
}
.chips {
  display: flex;
  gap: 6px;
  margin-top: 10px;
  overflow-x: auto;
  scrollbar-width: none;
}
.chips button {
  flex: none;
  padding: 4px 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  font-size: 13px;
  white-space: nowrap;
  color: var(--vp-c-text-2);
}
.chips button.on {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}
.count {
  opacity: 0.6;
}
.none {
  color: var(--vp-c-text-2);
}
h2 {
  margin-top: 32px;
  border-top: 0;
  padding-top: 0;
}
.cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 16px;
  margin: 12px 0 0;
  padding: 0;
  list-style: none;
}
.cards li {
  margin: 0;
}
.card {
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
  color: inherit;
  text-decoration: none;
  transition:
    border-color 0.15s,
    transform 0.15s;
}
.card:hover {
  border-color: var(--vp-c-brand-1);
  transform: translateY(-2px);
}
.picture {
  position: relative;
  aspect-ratio: 16 / 10;
  background: #1b2a3d;
}
.picture img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.placeholder {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  padding: 16px;
  background: radial-gradient(circle at 30% 20%, #2e4c6d, #0d1726);
  color: #e9edf3;
  font-weight: 600;
  text-align: center;
}
.badge {
  position: absolute;
  top: 8px;
  left: 8px;
  padding: 1px 8px;
  border-radius: 999px;
  background: var(--vp-c-brand-1);
  color: var(--vp-c-white);
  font-size: 12px;
  font-weight: 600;
}
.text {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px 12px;
}
.description {
  flex: 1;
  color: var(--vp-c-text-2);
  font-size: 13px;
  line-height: 1.45;
}
.description code {
  font-size: 12px;
}
.versions {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 6px;
}
.versions span {
  padding: 0 6px;
  border-radius: 4px;
  background: var(--vp-c-default-soft);
  color: var(--vp-c-text-2);
  font-size: 11px;
}
</style>
