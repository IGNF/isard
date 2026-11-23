# Shader layers

Your geometry drawn with your own WGSL among the layers: you give the vertices' attributes (and indices, instances),
the map draws them as a material of its core described at run time (`isard_core::draw::custom`), so on WebGPU and on
the WebGL2 fallback alike (naga translates your WGSL to GLSL there), and natively by any backend (wgpu, Metal) through
the scene's custom layer (`isard_scene::custom`). It is drawn in the frame's pass, with its depth and antialiasing; a solid one casts the sun's shadows
and hides the labels behind it; a pickable one is picked as the map's own features. For what a
[custom layer](./custom) would draw with raw WebGPU, where the page must work without WebGPU too.

::: code-group

```ts [TypeScript]
const columns = map.addShaderLayer({
  anchor: [2.3488, 48.8534],                          // the frame's origin: x east, y north, z up, in metres
  code: `
    struct Out {
      @builtin(position) position: vec4f,
      @location(0) @interpolate(flat) column: u32,
    }

    @vertex
    fn vertex(v: Vertex) -> Out {
      var out: Out;

      out.position = isard_clip(vec3f(v.corner.xy * u.radius + v.offset, v.corner.z * v.height));
      out.column = v.instance_index;

      return out;
    }

    @fragment
    fn fragment(in: Out) -> @location(0) vec4f {
      return isard_color(vec4f(0.2, 0.5, 0.8, 1.0), in.column);  // the color, or in the picking its feature's
    }`,
  attributes: {
    corner: { data: prism, size: 3 },                 // a vertex
    offset: { data: centres, size: 2, instanced: true }, // an instance
    height: { data: heights, size: 1, instanced: true },
  },
  blend: 'opaque',                                    // solid: shadows, labels hidden behind it
  pickable: true,
  uniforms: { radius: 40 },
});
map.on('hoverfeature', ({ hit }) => hit?.layer === columns && console.log('column', hit.index));
```

```python [Python]
columns = m.add_shader_layer(
    anchor=[2.3488, 48.8534],
    code=CODE,  # the same WGSL
    attributes={
        "corner": {"data": prism, "size": 3},
        "offset": {"data": centres, "size": 2, "instanced": True},
        "height": {"data": heights, "size": 1, "instanced": True},
    },
    blend="opaque",
    pickable=True,
    uniforms={"radius": 40},
)
```

:::

- The code defines `@vertex fn vertex(v: Vertex) -> …` and `@fragment fn fragment(…) -> @location(0) vec4f`; the
  structs between them are yours.
- `struct Vertex` is made from `attributes`, in their order: each `f32`, `vec2f`, `vec3f` or `vec4f` (`size` 1 to 4),
  per vertex or per instance (`instanced`); then `vertex_index` and `instance_index`. 8 attributes at most.
- `isard_clip(p: vec3f) -> vec4f`: the clip position of a point of the frame at `anchor` (and `altitude`, metres above
  the ellipsoid as the relief is drawn), in metres east, north and up, exact at any zoom (made in double precision
  relative to the camera), in the view drawn: the camera's, or the sun's for the shadows.
- `isard_color(color, feature)`: what `fragment` returns. The color (its alpha not premultiplied), or in the picking
  pass the color of `feature`, the hit's `index`.
- `isard.size` (the canvas, device pixels), `isard.time` (seconds: for an animation, ask for frames with
  `map.requestRender()`), `isard.pixel_ratio`, `isard.zoom`; the view's WGSL (`view`).
- Uniforms and textures as a [ground shader](./ground)'s: `u.<name>`, `setUniform`; `setTexture`, `updateTexture`,
  sampled with `isard_linear` or `isard_nearest`, in the vertex shader too.
- `indices` (none: in the vertices' order), `vertices` (none: as many as the attributes hold; given, a shape made in
  `vertex` from `vertex_index` alone), `instances` (none: as many as the instanced attributes hold, else one);
  `setAttribute`, `setIndices`, `setCounts` change them.
- `topology`: `'triangles'` (default), `'triangle-strip'`, `'lines'`, `'line-strip'`, `'points'` (one pixel).
  `cull`: the back faces left out (the triangles clockwise on screen).
- `blend`: `'alpha'` (default), `'additive'`, `'opaque'`. `solid` (default: opaque only): it hides what is drawn after
  it, casts the sun's shadows, hides the labels behind it, stands under the pointer (`surfaceAt`) and in the viewshed.
  Any layer is hidden by what stands before it.
- `setAnchor`, `setVisible`. Drawn on the copy of the world nearest the view's center.
- The names prefixed `isard_` (and `ISARD_`) are the engine's. A shader that does not compile is reported in the
  browser's console, the layer drawing nothing.

<LiveExample slug="shader-layer" height="440px" />
