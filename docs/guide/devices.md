# Weaker GPUs and phones

A map that runs at 60 frames a second on a desktop's graphics card may not on a laptop's integrated GPU or on a phone.
Three settings adapt it: `quality` (how many pixels, how much detail, how many workers), `antialias` (the edges of the
3D surfaces smoothed or not) and `workers` (the work done off the main thread). This page says what each one costs and
saves; [Performance](./performance) gives the measures.

## WebGPU on the computers

isard draws through WebGPU only: the computers its applications run on must have it, a GPU able to and a browser
giving it. Where a browser gives no WebGPU device, `GeoMap.create` rejects with an error that says so
(`isard: WebGPU is not available…`), and the map is not made.

| Browser | WebGPU |
|---|---|
| Chrome, Edge on Windows, macOS, ChromeOS | on by default |
| Chrome on Linux | through Vulkan, which Chrome leaves off on many configurations: turn it on (below) |
| Safari 26 on macOS, iOS and iPadOS | on by default |
| Chrome and the Android System WebView 121 or later, Android 12 or later | on by default with a Qualcomm (Adreno) or ARM (Mali) GPU |
| Firefox 141 or later on Windows | on by default |
| Firefox 147 or later on a Mac with Apple silicon | on by default |
| Firefox on Linux, or on a Mac with an Intel processor | off, but in Firefox Nightly: turn it on (below) |

### Chrome on Linux: turning Vulkan on

Without Vulkan, Chrome on Linux offers pages no WebGPU device fit for isard (only a "compatibility mode" one over
OpenGL ES): the console says `No available adapters` and the map is not made.

1. Open `chrome://flags/#enable-vulkan`, set **Vulkan** to *Enabled*, and click **Relaunch**.
2. Check `chrome://gpu`: **Vulkan** says *Enabled* and **WebGPU** *Hardware accelerated*; under *Dawn Info*, a
   *Vulkan backend* adapter of the computer's GPU is *Available*.
3. Still none: `chrome://flags/#enable-unsafe-webgpu` (*Unsafe WebGPU Support*) too, and relaunch.

The same from a terminal, or in the launcher of a managed fleet:

```sh
google-chrome-stable --enable-features=Vulkan --use-angle=vulkan
```

On a laptop with two GPUs (Intel and NVIDIA) under Wayland, Vulkan may misbehave in some drivers: should Chrome draw
badly, set the flag back to *Default*.

### Firefox on Linux: turning WebGPU on

Firefox has WebGPU on Linux, turned off in its releases: Mozilla turns it on by default in Nightly only
([its experimental features](https://developer.mozilla.org/en-US/docs/Mozilla/Firefox/Experimental_features)).

1. Open `about:config` and accept the warning.
2. Search `dom.webgpu.enabled` and set it to `true`.
3. Reload the map's page. Still none: `about:support`, under *Graphics*, says what Firefox makes of the GPU.

On a managed fleet, Firefox reads the same setting from the profile's `user.js`:

```js
user_pref('dom.webgpu.enabled', true);
```

The setting is experimental, and isard's checks do not run in Firefox: where a map must work, prefer Chrome with Vulkan.

## What a frame costs the GPU

<div class="isard-fig">
<svg viewBox="0 0 760 250" role="img" aria-labelledby="gpu-cost-title">
  <title id="gpu-cost-title">A frame's GPU cost: pixels drawn, times how often each is drawn over, times the samples of each pixel</title>
  <rect class="box" x="10" y="10" width="210" height="110" rx="10" />
  <text class="title" x="115" y="42" text-anchor="middle">Pixels drawn</text>
  <text class="text" x="115" y="68" text-anchor="middle">the canvas's size times</text>
  <text class="text" x="115" y="86" text-anchor="middle">the device's pixel ratio</text>
  <text class="text" x="115" y="104" text-anchor="middle">(a phone: 2 to 3, ×4 to ×9)</text>
  <text class="op" x="245" y="74" text-anchor="middle">×</text>
  <rect class="box" x="275" y="10" width="210" height="110" rx="10" />
  <text class="title" x="380" y="42" text-anchor="middle">Times drawn over</text>
  <text class="text" x="380" y="68" text-anchor="middle">translucent layers blended</text>
  <text class="text" x="380" y="86" text-anchor="middle">over each other: a network's</text>
  <text class="text" x="380" y="104" text-anchor="middle">wide halo, shadows, the night</text>
  <text class="op" x="510" y="74" text-anchor="middle">×</text>
  <rect class="box" x="540" y="10" width="210" height="110" rx="10" />
  <text class="title" x="645" y="42" text-anchor="middle">Samples a pixel</text>
  <text class="text" x="645" y="68" text-anchor="middle">multisampling (MSAA): each</text>
  <text class="text" x="645" y="86" text-anchor="middle">blended pixel written 4 times,</text>
  <text class="text" x="645" y="104" text-anchor="middle">bandwidth a laptop lacks</text>
  <line class="line" x1="115" y1="120" x2="115" y2="150" />
  <line class="line" x1="380" y1="120" x2="380" y2="150" />
  <line class="line" x1="645" y1="120" x2="645" y2="150" />
  <rect class="knob" x="10" y="150" width="210" height="88" rx="10" />
  <text class="code" x="115" y="178" text-anchor="middle">quality: 'medium'</text>
  <text class="text" x="115" y="198" text-anchor="middle">1.5 a CSS pixel at most;</text>
  <text class="code" x="115" y="222" text-anchor="middle">'low': 1</text>
  <rect class="knob" x="275" y="150" width="210" height="88" rx="10" />
  <text class="text" x="380" y="174" text-anchor="middle">the layers' styles (a halo</text>
  <text class="text" x="380" y="192" text-anchor="middle">narrower); a network's halo</text>
  <text class="text" x="380" y="210" text-anchor="middle">is drawn at half resolution;</text>
  <text class="code" x="380" y="230" text-anchor="middle">'low': no shadows</text>
  <rect class="knob" x="540" y="150" width="210" height="88" rx="10" />
  <text class="code" x="645" y="178" text-anchor="middle">antialias: false</text>
  <text class="text" x="645" y="198" text-anchor="middle">one sample: lines and halos</text>
  <text class="text" x="645" y="216" text-anchor="middle">stay smooth, 3D edges</text>
  <text class="text" x="645" y="232" text-anchor="middle">become a little jagged</text>
</svg>
</div>

The three factors multiply. A desktop's graphics card has the bandwidth for all of them; an integrated GPU (a laptop's
Intel or AMD) and a phone have far less. Which one to cut depends on the map:

- **Many pixels** (a high-density screen, a phone): `quality: 'medium'` draws at most 1.5 device pixels a CSS pixel,
  `'low'` one. On a phone this is the largest gain, in time and in memory.
- **Layers drawn many times over the same pixels** (a network's wide halo over a region, translucent fills): this is
  where multisampling costs the most, each blended pixel written four times. `antialias: false` removes it: an IGN application,
  the network of Île-de-France with a halo 46 px wide, went from 21 to 53 frames a second on an Intel UHD.
- **A mostly opaque map** (a basemap, buildings, 3D Tiles): each pixel is written about once, and multisampling costs
  little. Keep it: it smooths the edges of the 3D surfaces.

## Antialiasing

`antialias` (default true) is set when the map is created, for the whole map. Lines, networks, their halos, labels and
circles smooth their own edges in their shaders: without multisampling they look the same. Only the edges of the 3D
surfaces (buildings, 3D Tiles, models, the relief's silhouettes against the sky) show their pixels.

```ts
// A laptop's integrated GPU, a network with a wide halo
const map = await GeoMap.create(element, { antialias: false });
```

On a phone, multisampling also costs memory: four samples of color and depth a pixel. At a pixel ratio of 3, about
80 MB more for the canvas (an estimate), where iOS closes a page at about a gigabyte. Its GPU renders in tiles and
resolves the samples on chip: the time it costs there is lower than on a laptop.

Whatever the method, there is a trade-off:

| Method | Cost | Smoothing | In isard |
|---|---|---|---|
| Multisampling (MSAA) | low on opaque surfaces, up to four times a blended pixel | very good on 3D edges | `antialias: true` (default) |
| None | none | lines and halos smooth themselves, 3D edges do not | `antialias: false` |
| FXAA (a pass over the finished picture) | about 1 ms, whatever the layers | fair, a little blur | not in isard |

Not built: multisampling for the 3D surfaces only, FXAA or none at lower qualities, stepped down by `quality: 'auto'`
while the map runs ([#140](https://github.com/IGNF/isard/issues/140), closed when the engine moved to WebGPU, its
comparison kept for it).

## Work off the main thread

<div class="isard-fig">
<svg viewBox="0 0 760 236" role="img" aria-labelledby="workers-title">
  <title id="workers-title">The main thread moves the camera and draws; the workers decode and cut the tiles</title>
  <defs>
    <marker id="isard-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto">
      <path class="head" d="M0,0 L10,5 L0,10 z" />
    </marker>
  </defs>
  <rect class="lane" x="10" y="10" width="740" height="60" rx="10" />
  <text class="title" x="26" y="36">Main thread</text>
  <text class="text" x="26" y="56">one frame every 16 ms</text>
  <rect class="task" x="200" y="22" width="170" height="36" rx="6" />
  <text class="text" x="285" y="45" text-anchor="middle">camera, your code</text>
  <rect class="task" x="380" y="22" width="170" height="36" rx="6" />
  <text class="text" x="465" y="45" text-anchor="middle">draw calls (WebGPU)</text>
  <rect class="task" x="560" y="22" width="170" height="36" rx="6" />
  <text class="text" x="645" y="45" text-anchor="middle">tiles uploaded</text>
  <rect class="lane" x="10" y="110" width="740" height="116" rx="10" />
  <text class="title" x="26" y="136">Workers</text>
  <text class="code" x="26" y="158">'high': up to 4</text>
  <text class="code" x="26" y="178">'medium': 2</text>
  <text class="code" x="26" y="198">'low': 1</text>
  <rect class="task" x="200" y="122" width="170" height="44" rx="6" />
  <text class="text" x="285" y="141" text-anchor="middle">vector tiles cut</text>
  <text class="text" x="285" y="158" text-anchor="middle">and styled, labels shaped</text>
  <rect class="task" x="380" y="122" width="170" height="44" rx="6" />
  <text class="text" x="465" y="141" text-anchor="middle">3D Tiles decoded</text>
  <text class="text" x="465" y="158" text-anchor="middle">(Draco, meshopt, KTX2)</text>
  <rect class="task" x="560" y="122" width="170" height="44" rx="6" />
  <text class="text" x="645" y="141" text-anchor="middle">relief and raster</text>
  <text class="text" x="645" y="158" text-anchor="middle">images decoded</text>
  <text class="text" x="465" y="210" text-anchor="middle">decoded vector tiles kept: 192 / 64 / 32 MB</text>
  <path class="arrow" d="M285,122 C285,92 590,96 590,62" />
  <path class="arrow" d="M465,122 C465,94 645,96 645,62" />
  <path class="arrow" d="M680,122 C690,100 700,90 700,62" />
</svg>
</div>

The main thread only moves the camera, runs your code and draws: what takes time (decoding, cutting tiles) runs in
workers, and their results arrive as data ready to upload. Each worker has its own memory, its decoded tiles and its
modules: more workers load faster, and cost memory a phone may not have. `quality` caps them: up to four at `'high'`
(keeping 192 MB of decoded vector tiles in all), two at `'medium'` (64 MB), one at `'low'` (32 MB); on a touch screen
(a phone, a tablet), two and 64 MB at most whatever the level, its pixels and shadows kept. A decoded tile
keeps its coordinates and its features' properties in a few buffers for each of its layers: a tile of Paris's
middle takes some 4 MB of a worker's heap, a village's under 1. On a phone, Paris tilted over twelve moves held 640 MB at `'medium'` against over a
gigabyte at `'high'`.

`workers` sets how many decode the 3D Tiles (default: the processor's cores less one, from 1 to 4; `quality` caps
them); `workers: false` decodes on the main thread, the relief too (a page that cannot run
workers).

## GPU memory

The tiles the layers keep share one budget, `memory` (megabytes): the meshes of the 3D Tiles, the nodes of the point
clouds, and the pools of the rasters' tiles (the relief's included), which hold their memory from their creation (64 MB
for tiles of 256 pixels, up to 96 MB for larger ones). Past it, the tiles drawn least recently are unloaded, whichever
their layer, never those of the frame; a view wanting more than the budget keeps what it has, coarser parents
standing in. The pools leave the tiles 64 MB at least.

`'auto'`, the default, gives 256 MB on a touch screen (a phone, a tablet: iOS closes a page past about a gigabyte, the
page's workers and vector tiles included) and 1024 MB elsewhere. `map.memory()` says what each layer holds:

```ts
const map = await GeoMap.create(element, { memory: 384 });

const { budget, held, layers } = map.memory();
console.log(`${(held / 2 ** 20).toFixed(0)} of ${(budget / 2 ** 20).toFixed(0)} MB`);
```

The vector tiles count too (their buffers and tables, in `map.memory()`), the other tiles going first: they are those
of the view, none kept out of it, and `quality` sets how far toward the horizon they go. They weigh little on the GPU
(Paris by night at a phone's size: 15 to 45 MB); the page's memory is mostly its JavaScript and its workers'.

A 3D Tiles tile unloaded past the budget and seen again (a pan back, an orbit round a city) is downloaded and decoded
again, from the browser's HTTP cache when its server lets it keep the tile, as CesiumJS and 3DTilesRendererJS do.

## A GPU device lost

A phone takes its GPU's memory back from a page that holds too much, or its GPU process restarts: WebGPU loses the
map's device, and with it everything on the GPU. The map makes itself again at once, its camera, settings and layers
as they were, and lighter so as not to lose it again: at each loss the low quality (one pixel a CSS pixel, no sun's
shadows, fewer tiles far away) and half the GPU memory budget. Where the browser gives no new WebGPU device, the map
reports it once (the browser's error as its `cause`) and draws nothing more: the `ready` of its layers rejects with that
error.

The `'gpulost'` event tells each loss once its outcome is known: the new engine drawing (`restored: true`), or no new
device (`restored: false`), for the page to say so or to make the map again later:

```ts
map.on('gpulost', ({ reason, losses, restored }) =>
  console.warn(restored ? `GPU lost (${reason}), #${losses}` : 'GPU lost, no new device: the map stopped'),
);
```

## Which settings, by device

| Device | Settings | Why |
|---|---|---|
| Desktop, a graphics card of its own | the defaults | the bandwidth for every pixel and sample |
| Laptop, integrated GPU (Intel UHD, AMD Radeon graphics) | `quality: 'auto'`; `antialias: false` with wide translucent layers | multisampling's cost on blended pixels; fewer pixels once the frames slow down |
| Phone, tablet (a browser, an app's WebView) | `quality: 'auto'` or `'medium'`; `targetFrameRate: 30` for a map that keeps moving; `antialias: false` to save memory; `memory: 'auto'` (256 MB); `maxPitch: 65` over a city | half the frames, the battery and the heat; three times the pixels a CSS pixel; a page closed at about a gigabyte; the horizon's vector tiles (Paris by night: some 130 MB more at 70° than at 65°) |
| An old or weak device | `quality: 'low'` | one pixel a CSS pixel, no sun's shadows, one worker |
| A browser without WebGPU (Chrome on Linux without Vulkan, Firefox on Linux) | [turn WebGPU on](#webgpu-on-the-computers) | isard draws through WebGPU only |

`quality: 'auto'` starts at `'high'` and draws less while the frames of a move are slow: fewer pixels first, the still
map sharp again, then the levels, told by the `'quality'` event. It draws more again once the frames are fast
([how it decides](./performance#quality)):

```ts
const map = await GeoMap.create(element, { quality: 'auto', antialias: false });
map.on('quality', ({ quality }) => console.log('level:', quality));
```

To measure on your own device: `bun run perf moves` (the camera moves of the benchmark, isard against MapLibre),
`bun run perf` (the heavy examples), and the frames and memory of your page in the browser's performance panel.
`bun run perf phone` emulates an iPhone over Paris tilted 65°, twelve long moves, and adds up after each what isard
holds: its JavaScript heaps (the page's and its workers'), their WebAssembly memories and its GPU memory, checked
against 768 MB (iOS's gigabyte, less Safari's own): some 625 MB at most, 830 MB before the workers were capped on
touch screens. A real phone's measure stays Xcode's Memory instrument.

<style>
.isard-fig { margin: 16px 0; }
.isard-fig svg { width: 100%; height: auto; max-width: 760px; display: block; }
.isard-fig .box { fill: var(--vp-c-bg-soft); stroke: var(--vp-c-divider); stroke-width: 1.5; }
.isard-fig .knob { fill: var(--vp-c-brand-soft); stroke: var(--vp-c-brand-1); stroke-width: 1.5; }
.isard-fig .title { fill: var(--vp-c-text-1); font: 600 16px var(--vp-font-family-base); }
.isard-fig .text { fill: var(--vp-c-text-2); font: 13px var(--vp-font-family-base); }
.isard-fig .code { fill: var(--vp-c-brand-1); font: 600 13px var(--vp-font-family-mono); }
.isard-fig .op { fill: var(--vp-c-text-2); font: 600 28px var(--vp-font-family-base); }
.isard-fig .line { stroke: var(--vp-c-divider); stroke-width: 1.5; }
.isard-fig .lane { fill: var(--vp-c-bg-soft); stroke: var(--vp-c-divider); stroke-width: 1.5; }
.isard-fig .task { fill: var(--vp-c-brand-soft); stroke: var(--vp-c-brand-1); stroke-width: 1.2; }
.isard-fig .arrow { stroke: var(--vp-c-brand-1); stroke-width: 1.5; fill: none; marker-end: url(#isard-arrow); }
.isard-fig .head { fill: var(--vp-c-brand-1); }
</style>
