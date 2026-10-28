# React

`isard/react` gives the map and what it shows as React components: a map created when it mounts and destroyed when it
unmounts; layers, markers, popups and panels added with their component and removed with it; their props changes sent
as the least each one needs.

```tsx
<IsardMap center={[2.3499, 48.8566]} zoom={15} style={{ height: 480 }}>
  <Layer type="lines" data={routes} color="#0057b8" width={3} />
  <Marker lonLat={[2.3499, 48.853]} />
</IsardMap>
```

- **Declarative**: the map, its layers and overlays are components; a changed prop updates the layer in place
  (`setData`, `setStyle`…), never more than it needs.
- **Typed**: every prop is the option of the TypeScript API it stands for, checked by the compiler.
- **Escape hatch**: the ref and `useMap()` give the `GeoMap` for everything without a component.

## Where to go next

- [Getting started](./getting-started): install, requirements, a first map.
- [The map](./map) and [hooks](./hooks): `<IsardMap>`, its props and events, `useMap`, `useMapEvent`.
- [Layers](./layers), [markers, popups, panels](./overlays), [viewsheds and swipe](./effects).
- The [examples](../examples/): each one shows its React source next to the TypeScript one.
- [React Native](../mobile/react-native/): the map in an app's WebView, `isard-react-native`.
