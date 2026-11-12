<script setup lang="ts">
import { withBase } from 'vitepress';
import { data } from '../../examples/gallery.data.ts';

/** The home page's atlas: what the examples draw, as their pictures (the mobile app's, copied by scripts/docs.ts),
 * each one opening its example */
const PIECES: { slug: string; title: string; line: string; wide?: boolean; tall?: boolean }[] = [
  { slug: 'vector-night', title: 'Paris by night', line: 'The 3D vector map once the sun has set', tall: true },
  {
    slug: 'batiments-3d',
    title: 'Bâtiments 3D',
    line: 'The IGN’s buildings of France, roofs from the LiDAR',
    wide: true,
  },
  { slug: 'wind', title: 'Wind', line: 'A weather model’s wind, read from its GRIB2 file' },
  { slug: 'pointcloud', title: 'LiDAR HD', line: 'Notre-Dame from the IGN’s point clouds' },
  { slug: 'smithsonian', title: 'Discovery', line: 'The Smithsonian’s scan, at full size', tall: true },
  { slug: 'tiles3d', title: 'Photomesh', line: 'Lille in 3D Tiles, 5 cm' },
  { slug: 'relief', title: 'Mont Blanc', line: 'The relief and your own shader on it' },
  { slug: 'panoramax-360', title: 'Street level', line: 'Panoramax’s 360° photos, walked through', wide: true },
  { slug: 'network', title: 'Travel times', line: 'A whole network recolored at every move' },
  { slug: 'viewshed-mesh', title: 'Viewshed', line: 'What an observer sees from a cathedral' },
  { slug: 'mars', title: 'Mars', line: 'Viking’s mosaic on its relief' },
  { slug: 'flood', title: 'Flood', line: 'The Seine at its June 2016 height' },
];
</script>

<template>
  <section class="atlas" aria-labelledby="atlas-title">
    <div class="intro">
      <h2 id="atlas-title">Drawn by isard</h2>
      <p>Each picture is an example running in the browser. Open one: its map is live, its code beside it.</p>
    </div>
    <ul class="grid">
      <li v-for="piece in PIECES" :key="piece.slug" :class="{ wide: piece.wide, tall: piece.tall }">
        <a :href="withBase(`/examples/${piece.slug}`)">
          <img :src="withBase(`/live/gallery/${piece.slug}.jpg`)" :alt="piece.title" loading="lazy" />
          <span class="caption">
            <strong>{{ piece.title }}</strong>
            <span>{{ piece.line }}</span>
          </span>
        </a>
      </li>
    </ul>
    <p class="all"><a :href="withBase('/examples/')">All {{ data.examples.length }} examples</a></p>
  </section>
</template>

<style scoped>
.atlas {
  /* Wall to wall, out of the page's column */
  width: 100vw;
  margin: 56px 0 0 calc(50% - 50vw);
  padding: 72px 24px 64px;
  /* The night over the relief: the band where the pictures glow */
  background: #0d1726;
  color: #e9edf3;
}
.intro,
.grid,
.all {
  max-width: 1280px;
  margin-left: auto;
  margin-right: auto;
}
.intro h2 {
  margin: 0;
  padding: 0;
  border: 0;
  color: #fff;
  font-family: 'Archivo', var(--vp-font-family-base);
  font-stretch: 125%;
  font-weight: 700;
  font-size: clamp(30px, 4.4vw, 52px);
  line-height: 1.05;
  letter-spacing: -0.01em;
}
.intro p {
  margin: 14px 0 32px;
  max-width: 560px;
  color: #a9b4c4;
  font-size: 17px;
  line-height: 1.55;
}
.grid {
  list-style: none;
  padding: 0;
  display: grid;
  /* Four columns: the twelve pictures, wide and tall ones among them, fill whole rows */
  grid-template-columns: repeat(4, minmax(0, 1fr));
  grid-auto-rows: 200px;
  grid-auto-flow: dense;
  gap: 10px;
}
.grid li {
  margin: 0;
}
.grid .tall {
  grid-row: span 2;
}
.grid .wide {
  grid-column: span 2;
}
.grid a {
  position: relative;
  display: block;
  height: 100%;
  overflow: hidden;
  border-radius: 6px;
  background: #1a2537;
  color: inherit;
  text-decoration: none;
}
.grid img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  transition: transform 0.5s ease;
}
.caption {
  position: absolute;
  inset: auto 0 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 36px 14px 12px;
  background: linear-gradient(transparent, rgb(8 14 24 / 0.86));
  font-size: 13px;
  line-height: 1.35;
  color: #c5cfdc;
}
.caption strong {
  font-family: 'Archivo', var(--vp-font-family-base);
  font-stretch: 112%;
  font-size: 16px;
  font-weight: 650;
  color: #fff;
}
/* Answering the pointer and the keyboard: the picture comes closer */
.grid a:hover img,
.grid a:focus-visible img {
  transform: scale(1.05);
}
.grid a:focus-visible {
  outline: 3px solid #fdae61;
  outline-offset: 2px;
}
.all {
  margin-top: 28px;
  font-size: 16px;
}
.all a {
  color: #fdae61;
  font-weight: 600;
  text-decoration: none;
  border-bottom: 1px solid currentColor;
}
@media (max-width: 900px) {
  .grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
@media (max-width: 640px) {
  /* The pictures' names alone: the lines need more room than a phone's column */
  .caption > span {
    display: none;
  }
  .grid {
    grid-template-columns: 1fr 1fr;
    grid-auto-rows: 170px;
  }
  .grid .wide {
    grid-column: span 2;
  }
}
@media (prefers-reduced-motion: reduce) {
  .grid img {
    transition: none;
  }
}
</style>
