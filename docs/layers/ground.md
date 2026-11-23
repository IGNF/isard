# Ground shaders

Your fragment shader, run over the ground itself: the ground tiles the basemap just drew are drawn once more with it,
so it lies on the relief exactly as the basemap does, at any tilt, one fragment per pixel of ground where it shows.
For fields the application computes and the GPU draws: water depth from a terrain grid and levels per river section,
heat maps, distances.

::: code-group

```ts [TypeScript]
const water = map.addGround({
  anchor: [x0Lon, y0Lat],                       // the offsets are taken from here
  bounds: [west, south, east, north],           // only the ground there is drawn again
  code: `
    fn ground(offset: vec2f) -> vec4f {
      let cell = vec2i(floor(offset * ISARD_CIRCUMFERENCE / u.cell));
      let depth = u.level - f32(textureLoad(terrain, cell, 0).r) / 100.0;  // cm, r16ui
      if (depth <= 0.0) {
        return vec4f(0.0);
      }
      let a = mix(0.6, 0.9, clamp(depth / 3.0, 0.0, 1.0));
      return vec4f(vec3f(0.1, 0.4, 0.8) * a, a);  // premultiplied alpha
    }`,
  textures: { terrain: { format: 'r16ui', width, height, data: terrain } },
  uniforms: { level: 12, cell: cellMercatorMetres },
});
water.setUniform('level', 13.5);
water.updateTexture('terrain', rows, { y: 0, width, height: 64 }); // a region, a few KB per step
```

```python [Python]
water = m.add_ground(
    anchor=[x0_lon, y0_lat],                      # the offsets are taken from here
    bounds=[west, south, east, north],            # only the ground there is drawn again
    code="""
    fn ground(offset: vec2f) -> vec4f {
      let cell = vec2i(floor(offset * ISARD_CIRCUMFERENCE / u.cell));
      let depth = u.level - f32(textureLoad(terrain, cell, 0).r) / 100.0;  // cm, r16ui
      if (depth <= 0.0) {
        return vec4f(0.0);
      }
      let a = mix(0.6, 0.9, clamp(depth / 3.0, 0.0, 1.0));
      return vec4f(vec3f(0.1, 0.4, 0.8) * a, a);  // premultiplied alpha
    }""",
    # Typed arrays made in the page (the names as WGSL reads them): the terrain's centimetres
    textures=js(
        f"fetch('{terrain_url}').then((r) => r.arrayBuffer()).then((b) => ({{"
        f"terrain: {{ format: 'r16ui', width: {width}, height: {height}, data: new Uint16Array(b) }} }}))"
    ),
    uniforms={"level": 12, "cell": cell_mercator_metres},
)
water.set_uniform("level", 13.5)
```

:::

- The code is WGSL: `fn ground(offset: vec2f) -> vec4f` returns the color of the ground there, premultiplied alpha
  (0 for nothing). The same code runs on WebGPU and on the WebGL2 fallback.
- `offset` is the Mercator offset of the pixel from `anchor`, exact to the millimetre at any zoom (worked out from the
  position relative to the camera, never from absolute f32 coordinates). Times `ISARD_CIRCUMFERENCE`: metres of EPSG:3857.
- Uniforms are declared once in `uniforms`, read as `u.<name>`: a number is an `f32`, 2 to 4 numbers a `vec2f` to
  `vec4f`, 9 or 16 a `mat3x3f` or `mat4x4f` (column major); another type with `{ type: 'u32', value: 3 }`. `setUniform`
  changes their values; `setBounds` moves the box drawn again.
- Textures in any format: `r8`, `r8ui`, `r16ui`, `r16i`, `r32ui`, `r32f`, `rg16ui`, `rg32f`, `rgba8`, `rgba8ui`,
  `rgba16ui`, `rgba32f`; 2D or 2D arrays (`depth`). Each is a global of its name (`texture_2d<f32>`, `<u32>` or `<i32>`
  for the integer formats), read with `textureLoad`, or sampled with `isard_linear` (`r8`, `rgba8`) or `isard_nearest`.
- Also there: `isard.zoom`, `isard.pixel_ratio`, and `fwidth` for pixel-wide lines. WGSL wants derivatives (`fwidth`,
  `textureSample`) before any branch that depends on the pixel: compute them first.
- The names prefixed `isard_` (and `ISARD_`) are the engine's: keep them out of your code, every other name is
  yours.
- A shader that does not compile is reported in the browser's console, the layer drawing nothing.
- Several ground layers with bounds (finer grids where they exist) draw only the tiles they meet.

<LiveExample slug="relief" height="440px" />
