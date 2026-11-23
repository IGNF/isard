# Viewsheds, effects, swipe, section box

## Viewshed

An observer's viewshed, with the options of `map.setViewshed` (`position`, `height`, `range`, `direction`, `tilt`,
`fov`, `verticalFov`, `visibleColor`, `hiddenColor`, `opacity`, `coneColor`, `altitude`, `volume`; see the
[viewshed](../examples/viewshed) example); several `<Viewshed>` are drawn together, each one added and removed with its
component:

Live: [Viewshed](../examples/viewshed).

```tsx
{observers.map((o) => (
  <Viewshed key={o.id} position={o.lonLat} height={o.height} range={800} direction={o.heading} fov={90} />
))}
```

The options are compared by value: a new position array at each render is no change.

## Effects over the frame

`<Effect>` is `map.addEffect` (see [Effects over the frame](../layers/custom#effects-over-the-frame)): its numbers and
whether it is drawn follow its props (`values`, `enabled`), a new `wgsl`, `depth`, `ids` or `order` makes it again. Keep
`values` in a memo or at the module's level.

Live: [Effects over the frame](../examples/effects).

```tsx
<IsardMap>
  <Effect wgsl={OUTLINE} depth values={OUTLINE_COLOR} enabled={outlined} />
  <Effect wgsl={GRADING} order={1} />
</IsardMap>
```

## Swipe

The `<Layer>` in a `<Swipe>` show on one side of a vertical line only, `position` CSS pixels from the left of the map,
the layers beneath them on the other side (see [Swipe](../layers/#comparing-two-layers-swipe)):

Live: [Swipe](../examples/swipe).

```tsx
const [x, setX] = useState(400);
<IsardMap basemap="ign-ortho">
  <Swipe position={x}>
    <Layer {...geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS.1950-1965')} type="raster" />
  </Swipe>
</IsardMap>
<input type="range" min={0} max={800} value={x} onChange={(e) => setX(Number(e.target.value))} />
```

`side: 'right'` shows them right of the line. Two meshes of the same place go each on its side: the layers in a
`<SwipeOther>` show on the other side of the line only.

Live: [Swipe on a mesh](../examples/swipe-mesh).

```tsx
<Swipe position={x}>
  <Layer type="tiles3d" url={mesh2018} />
  <SwipeOther>
    <Layer type="tiles3d" url={mesh2022} />
  </SwipeOther>
</Swipe>
```


## Section box

The map's clipping volume while mounted, with the options of `map.setClipVolume` (`shape`: `'box'`, `'cylinder'` or
`'polygon'`, and their `position`, `width`, `length`, `heading`, `radius`, `polygon`; `altitude`, `altitudeReference`,
`height`, `cut`, `sectionColor`, `handles`; see [a section box](../layers/models#a-section-box)); its handles' changes
told by `onChange`, to keep the volume in a state:

Live: [A section box](../examples/section-box).

```tsx
const [volume, setVolume] = useState<ClipVolume>({
  shape: 'cylinder',
  position: [2.35, 48.85],
  radius: 12,
  height: 20,
  handles: true,
});
<IsardMap>
  <Layer type="models" data={storey} instances={[instance]} />
  {on && <ClipVolume {...volume} onChange={setVolume} />}
</IsardMap>
```

Unmounted, the layers are whole again.
