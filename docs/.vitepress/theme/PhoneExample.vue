<script setup lang="ts">
import { withBase } from 'vitepress';

/** A live example of an app, its page in a phone's frame: the screen of a recent iPhone (390 × 844 CSS pixels), its
 * rounded glass, its island and its buttons, scaled down to `width` (330 px by default) */
const props = defineProps<{ slug: string; width?: number }>();
const SCREEN = { width: 390, height: 844 };
const scale = (props.width ?? 330) / SCREEN.width;
</script>

<template>
  <figure class="phone-example">
    <div
      class="phone"
      :style="{ width: `${SCREEN.width * scale + 24}px`, height: `${SCREEN.height * scale + 24}px` }"
    >
      <span class="button side" />
      <span class="button volume-up" />
      <span class="button volume-down" />
      <div class="screen" :style="{ width: `${SCREEN.width * scale}px`, height: `${SCREEN.height * scale}px` }">
        <iframe
          :src="withBase(`/live/${slug}/`)"
          :style="{ width: `${SCREEN.width}px`, height: `${SCREEN.height}px`, transform: `scale(${scale})` }"
          title="The example's app"
          allow="geolocation"
          loading="lazy"
        />
        <span class="island" />
      </div>
    </div>
    <figcaption>
      <a :href="withBase(`/live/${slug}/`)" target="_blank" rel="noopener">Open full page ↗</a>
    </figcaption>
  </figure>
</template>

<style scoped>
.phone-example {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  margin: 24px 0;
}
.phone {
  position: relative;
  box-sizing: border-box;
  padding: 12px;
  border-radius: 54px;
  background: #1b1c1f;
  box-shadow:
    inset 0 0 0 2px #3a3b40,
    inset 0 0 0 5px #111,
    0 18px 40px rgb(0 0 0 / 0.28);
}
.screen {
  position: relative;
  overflow: hidden;
  border-radius: 42px;
  background: #f2f2f0;
}
iframe {
  display: block;
  border: 0;
  transform-origin: 0 0;
}
/* The island at the top of the screen, over the app as on the phone */
.island {
  position: absolute;
  top: 9px;
  left: 50%;
  width: 31%;
  height: 26px;
  transform: translateX(-50%);
  border-radius: 999px;
  background: #000;
  pointer-events: none;
}
.button {
  position: absolute;
  width: 4px;
  border-radius: 2px;
  background: #2c2d31;
}
.side {
  right: -3px;
  top: 22%;
  height: 11%;
}
.volume-up,
.volume-down {
  left: -3px;
  height: 7%;
}
.volume-up {
  top: 20%;
}
.volume-down {
  top: 29%;
}
figcaption {
  font-size: 13px;
}
figcaption a {
  text-decoration: none;
}
</style>
