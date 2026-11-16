# Immersive views

The map in a headset, the city round you, or laid on a table in the room through a phone's or a headset's cameras:
`map.enterXR` starts a WebXR session and draws each eye of it.

```ts
const map = await GeoMap.create(element, { center: [2.3488, 48.8534], zoom: 16, pitch: 60, renderer: 'webgl2' });

button.addEventListener('click', async () => {
  // Standing on the parvis of Notre-Dame, facing the cathedral, at 1:1; a trigger on the ground takes you there
  const session = await map.enterXR('immersive-vr', {
    center: [2.3478, 48.8533],
    heading: 95,
    onSelect: ({ lonLat, feature }) => {
      status.textContent = feature?.feature?.properties?.name ?? (lonLat ? lonLat.map((v) => v.toFixed(5)).join(', ') : '');
    },
  });

  await session.ended; // the user left it (or session.end())
});

// Paris on a table, a kilometre for every half metre: it follows the table the phone looks at, a tap lays it there
const table = await map.enterXR('immersive-ar', { scale: 2000 });
```

- A session draws **through WebGPU** where the browser binds WebXR to it (`XRGPUBinding`, still behind a flag in
  Chrome): a projection layer of the map's own device, each eye into its layer of the layer's texture. The map asks
  its adapter fit for immersive sessions (`xrCompatible`) when it is made, in such a browser only; a device cannot be
  made fit afterwards.
- Elsewhere it draws through the engine's **WebGL2 fallback**, the WebXR layer (`XRWebGLLayer`) on the map's own
  WebGL2 context: the map is made with `renderer: 'webgl2'`, as above, which works in every browser with WebXR.
  `enterXR` on a WebGPU map in a browser without the binding rejects and says so.
- It must start from a user's gesture (a click). `GeoMap.xrSupported(mode)` tells whether the browser offers the mode,
  to show the button where it does.
- **Placement**: `center` (the point of the map at the room's origin, on the floor; the map's center by default),
  `altitude` (metres above the ellipsoid; the ground there by default), `scale` (map metres a metre of the room: 1 in
  VR, 1000 in AR by default), `heading` (degrees from the room's forward to the map's north), `lift` (metres of the room
  above the floor: 0 in VR, 0.8 in AR). `session.setPlacement` moves it.
- Each eye is drawn as the map's own frame is: its layers, relief, buildings and shadows, the tiles chosen for what the
  eye sees, its labels facing it. The labels are placed for the first eye and both eyes show the same ones, placed anew
  every 300 ms at most and following the head in between, as while the map's camera moves. The map's own frames pause
  meanwhile; `session.end()` gives them back.
- **Controllers**: each one's ray is drawn to where it meets the map's ground, a square marking it. Its **trigger**
  there takes you to that point as you stand (`teleport`: in VR by default, not in AR, the map on its table) and calls
  `onSelect` with its `lonLat`, its `hand` and the `feature` its ray points at, nearest along it (a building, a road,
  a fill, a 3D tile: the picking drawn along the ray, a frame or two later), a façade without ground too (a tap on a
  phone's screen too). Its **grip** takes the map: one hand drags it,
  up and down too; both hands scale it by their distance and turn it by their direction. `session.getPlacement()` says
  where the map stands after these moves. The ground the rays meet is the plane at the map's point's altitude: the
  relief and the buildings are left out.
- **A real surface** in AR: where the device finds surfaces (WebXR's hit-test: most phones, the headsets seeing the
  room), the map follows the one it looks at (a table, the floor), its `center` on it and its `lift` the surface's,
  until a tap or a trigger lays it there (`surface: false`: the map stands at its `lift` in front of you at once, as
  where the device finds none). Laid, the controllers move it as above.

Without a headset, Meta's *Immersive Web Emulator* gives Chrome a Quest to try a session with.

See [Immersive views](../examples/xr).
