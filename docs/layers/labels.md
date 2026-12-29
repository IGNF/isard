# Labels

::: code-group

```ts [TypeScript]
map.addSymbols({
  data,                                  // points; lines are labelled at their middle, polygons at their centroid
  text: (p) => `${p.name}\n${p.level} m`,
  font: 'Noto Sans Bold',                // the default glyphs' fonts: Noto Sans Regular, Bold, Italic
  size: [[12, 11], [16, 14]],
  color: '#16324f',
  haloColor: '#fff',
  haloWidth: 1.6,
  anchor: 'top',
  offset: [0, 1.3],                      // ems
  maxWidth: 10,                          // ems, then the text wraps
  placement: 'point',                    // or 'line': along the line, following its bends, kept upright
  overlap: false,                        // true: always shown, hiding nothing
  height: 0,                             // metres over the ground: on a building's floor or roof
});
```

```python [Python]
m.add(
    "symbols",
    data,                                     # points; lines are labelled at their middle, polygons at their centroid
    text=js(r"(p) => `${p.name}\n${p.level} m`"),
    font="Noto Sans Bold",                    # the default glyphs' fonts: Noto Sans Regular, Bold, Italic
    size=[[12, 11], [16, 14]],
    color="#16324f",
    halo_color="#fff",
    halo_width=1.6,
    anchor="top",
    offset=[0, 1.3],                          # ems
    max_width=10,                             # ems, then the text wraps
    placement="point",                        # or "line": along the line, following its bends, kept upright
    overlap=False,                            # True: always shown, hiding nothing
    height=0,                                 # metres over the ground: on a building's floor or roof
)
```

:::

Text is drawn from signed distance fields (MapLibre's glyph format), loaded on first use from OpenFreeMap's fonts (the
`glyphs` option for others; a vector basemap's labels use the glyphs of its style). Lines break at `\n` and wrap at
`maxWidth`, `lineHeight` ems apart (1.2); runs can have their own scale and font, as MapLibre's `format`:

::: code-group

```ts [TypeScript]
text: (p) => [{ text: p.name }, { text: '\nno data', scale: 0.85, font: 'Noto Sans Italic' }],
```

```python [Python]
text = js(r"(p) => [{ text: p.name }, { text: '\nno data', scale: 0.85, font: 'Noto Sans Italic' }]")
```

:::

Labels are placed with every symbol layer sharing one collision grid, from the top layer down and in data order within
a layer: a label shows only where no label placed before it does. The application's symbol layers stay over a vector
basemap's labels, whichever was added first: a road shield or a street name of the basemap never takes their place.
As MapLibre's, the placement is worked out again every
300 ms while the map moves, and at once when it stops; in between the labels shown follow the map (texts along lines
following their bends), those coming into view waiting for the next placement. Far labels of a tilted view are smaller
(MapLibre's perspective ratio). A label stands on the ground (the relief under it), or `height` metres over it:
the names of the shops of a mall on their floor, as in [Inside a shopping mall](../examples/mall). Labels fade in and
out (300 ms, as MapLibre's), and keep their opacity as the tiles bringing them come again.

Labels are drawn over everything on a flat map (the hills hide them in relief). With `occluded: true`, a label is
hidden whole when something solid stands before its anchor (a building, a tree, a model), as Mapbox GL's Standard style
hides them: the depth of the solid scene is read at each label's anchor, taken from the sun's shadows when they drew it,
else drawn once a frame for the layer. A label in a building then needs its `height` on the roof. A hidden label still
takes its place in the collision grid.

### Along lines

With `placement: 'line'`, a text alone (without an icon) follows its line's bends: each glyph is placed at its
distance along the line from the label's anchor, turned with the line there, the text read left to right (the other
way along a line drawn right to left), on one line of text. In a tilted view the text lies on the ground along its
line, as MapLibre's, and does not show towards the horizon; a vector basemap's style may keep it facing the screen
(`text-pitch-alignment: 'viewport'`), these layers have no such option. It does not show where the line turns more than 45°
between two glyphs, or ends before the text does; each glyph takes its own box in the collision grid. A text with an
icon (a road shield) stays straight along the line's direction. A vector basemap's texts along lines come every
`symbol-spacing` (250 pixels by default) as MapLibre's, the placement keeping those that fit; a GeoJSON line is
labelled once, at its middle.

## Icons

::: code-group

```ts [TypeScript]
const pin = new Image();
pin.src = '/pin@2x.png';
await pin.decode();
map.addImage('pin', pin, { pixelRatio: 2 });  // an image, a canvas, ImageData, or { width, height, data }

map.addSymbols({
  data,
  text: (p) => p.name,
  icon: (p) => (p.open ? 'pin' : 'pin-grey'),  // an image of the map, now or added later; empty: none
  iconSize: 0.8,                          // or zoom stops
  iconAnchor: 'bottom',
  anchor: 'top',                          // the text under the anchor
  textOptional: true,                     // the icon alone where its text does not fit
});
```

```python [Python]
from PIL import Image

pin = Image.open("pin@2x.png").convert("RGBA")
# an image as RGBA bytes with its size
m.add_image("pin", {"width": pin.width, "height": pin.height, "data": pin.tobytes()}, pixel_ratio=2)

m.add(
    "symbols",
    data,
    text=prop("name"),
    icon=js("(p) => (p.open ? 'pin' : 'pin-grey')"),  # an image of the map; empty: none
    icon_size=0.8,                                    # or zoom stops
    icon_anchor="bottom",
    anchor="top",                                     # the text under the anchor
    text_optional=True,                               # the icon alone where its text does not fit
)
```

:::

Icons take their place beside their text: a label's text and icon each have their box in the collision grid, and both
show or neither, unless one is optional (`textOptional`, `iconOptional`, as MapLibre's `text-optional` and
`icon-optional`). `overlap` and `iconOverlap` take `true` (shown wherever, hiding nothing), `'allow'` (shown wherever,
still hiding the labels after it) or `'ignore'` (shown only where it fits, hiding nothing). An icon turns by
`iconRotate` (degrees), and with the map when `iconRotationAlignment` is `'map'` (along its line with the `'line'`
placement: a one-way arrow), is shifted by `iconOffset` (CSS pixels at size 1) and fades by `iconOpacity`. A signed
distance field image (`sdf: true`) is drawn in the `iconColor`.

`iconTextFit` stretches an icon around its text (`'width'`, `'height'` or `'both'`, with `iconTextFitPadding`): a road
shield. An image with stretchable zones (`stretchX`, `stretchY`, in image pixels) keeps its other parts at their size,
its rounded ends for instance, and frames the text with its `content` box; without them, the whole image stretches.

The images are packed on first use into one atlas, shared by the symbol layers. A vector basemap's icons come from the
sprite of its style (see [basemaps](../guide/basemaps#vector-tiles-of-your-own-style)).
