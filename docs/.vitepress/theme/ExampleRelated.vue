<script setup lang="ts">
import { useRoute, withBase } from 'vitepress';
import { computed } from 'vue';
import { data } from '../../examples/gallery.data.ts';

/**
 * Under an example's page: the version of isard it came with, and the other examples of its category (those that
 * share the most functions with it first), to go on from it
 */
const route = useRoute();
/** The example of the page: its name after `/examples/`, none elsewhere */
const slug = computed(() => /\/examples\/([\w-]+)$/.exec(route.path.replace(/\.html$|\/$/, ''))?.[1] ?? '');
const example = computed(() => data.examples.find((e) => e.slug === slug.value));

const related = computed(() => {
  const own = example.value;

  if (!own) return [];

  const shared = (other: (typeof data.examples)[number]) => other.api.filter((f) => own.api.includes(f)).length;

  return data.examples
    .filter((e) => e.slug !== own.slug && e.category === own.category)
    .sort((a, b) => shared(b) - shared(a))
    .slice(0, 4);
});
</script>

<template>
  <div v-if="example" class="related">
    <p class="since">
      {{ example.since ? `Since isard ${example.since}.` : 'New: in the next release of isard.' }}
      <a :href="withBase(`/examples/?category=${encodeURIComponent(example.category)}`)">{{ example.category }}</a>
    </p>
    <template v-if="related.length > 0">
      <h2>More in {{ example.category }}</h2>
      <ul>
        <li v-for="other in related" :key="other.slug">
          <a :href="withBase(`/examples/${other.slug}`)">
            <img v-if="other.thumb" :src="withBase(`/thumbs/${other.slug}.webp`)" alt="" loading="lazy" />
            <span v-else class="placeholder" />
            <strong>{{ other.title }}</strong>
          </a>
        </li>
      </ul>
    </template>
  </div>
</template>

<style scoped>
.related {
  margin-top: 48px;
  padding-top: 16px;
  border-top: 1px solid var(--vp-c-divider);
}
.since {
  display: flex;
  gap: 12px;
  justify-content: space-between;
  color: var(--vp-c-text-2);
  font-size: 14px;
}
h2 {
  margin: 24px 0 12px;
  border: 0;
  padding: 0;
  font-size: 18px;
}
ul {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
  gap: 12px;
  margin: 0;
  padding: 0;
  list-style: none;
}
li {
  margin: 0;
}
a {
  display: flex;
  flex-direction: column;
  gap: 6px;
  color: inherit;
  text-decoration: none;
  font-size: 14px;
}
img,
.placeholder {
  display: block;
  width: 100%;
  aspect-ratio: 16 / 10;
  object-fit: cover;
  border-radius: 8px;
  background: radial-gradient(circle at 30% 20%, #2e4c6d, #0d1726);
}
a:hover strong {
  color: var(--vp-c-brand-1);
}
</style>
