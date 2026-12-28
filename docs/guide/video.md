# Videos and photos in the scene

A video thrown onto the scene from the camera that filmed it, as it saw it: a street camera's stream on the buildings
it sees, a drone's video on the relief, a projector's show on a building's front. It lies on the relief, the 3D Tiles,
the extrusions and the models within the camera's angles of view and range, and is hidden where the camera does not
see: what stands before it in the camera's view keeps it off what lies behind. The relief within the camera's range
is loaded for it wherever the map looks, finer near it: a camera off screen stands at its true height and its hills
hide what lies behind them. The extrusions, 3D Tiles and models hide only as the map loaded them for its view.

::: code-group

```ts [TypeScript]
const video = map.addVideo({
  video: 'https://example.org/street.mp4', // or a <video> of the page: a file, an HLS or WebRTC stream
  camera: { position: [2.3512, 48.85675], height: 8, direction: 100, tilt: 5, fov: 45, range: 250 },
});

video.element.pause(); // the video element, as any other
video.setCamera({ ...camera, direction: 110 }); // turned
video.remove();
```

```python [Python]
m.add_video(
    video="https://example.org/street.mp4",
    camera={"position": [2.3512, 48.85675], "height": 8, "direction": 100, "tilt": 5, "fov": 45, "range": 250},
)
```

:::

| `camera` | |
|---|---|
| `position`, `height` | where the camera stands, metres above the ground (default 10) |
| `altitudeReference` | what `height` is above: `'ground'` (the default), `'sea'` (an aircraft's altitude) or `'ellipsoid'` (a GNSS height) |
| `direction`, `tilt`, `roll` | degrees clockwise from north it looks, above the horizon (negative below), about its axis (its right side down) |
| `fov`, `verticalFov` | its angles of view across and up (default 60, and the angle up from the video's width and height) |
| `range` | metres it throws the video to (default 500) |

A URL is played muted and looping; a video element of the page plays as the page wants (`video.element`: play, pause,
seek it). From another origin, the video must allow it (CORS). `opacity` (0 to 1) and `setOpacity` lay it over the
scene more or less.

The engine draws the solid scene's depth from the camera once a frame (1024 × 1024), and a pass over the screen lays
the video's colors on the pixels that view sees, compared as the [viewshed](../examples/viewshed) compares; the video's
frames are copied as they come (`requestVideoFrameCallback`), not at every frame of the map. As for the viewshed, only
what the map has loaded for its own view hides anything. [Example](../examples/video).

## A drone's video

A drone's or an aircraft's camera moves: its place, attitude and angles of view come with its video, frame by frame,
as KLV metadata (MISB ST 0601, the UAS Datalink Local Set). With `klv`, each frame is thrown from the camera it was
taken from, as the video plays:

```ts
const video = map.addVideo({
  video: 'https://example.org/flight.mp4',
  klv: 'https://example.org/flight.ts', // its MPEG-TS file, a stream of KLV packets alone, or their bytes
});

video.getPackets(); // the packets the engine read: their time, the platform's attitude, the sensor's place, angles and fields of view
```

- **The packets**: `parseKlv` reads an MPEG-TS stream (the video's own file: its metadata's elementary stream, each
  packet timed by its PES time stamp, else by the video's last frame before it in the stream, from the video's first)
  or a stream of packets alone (timed by their Precision Time Stamp, from the first: the video's start).
- **The camera** of a packet (`klvCamera`) stands at the sensor's place, its altitude above sea level
  (`altitudeReference: 'sea'`), and looks at the frame's center the packet gives, at the relief's altitude there: the
  platform's and the sensor's angles of a packet often disagree with its center by degrees, which at kilometres puts
  the image elsewhere. Without a center, the platform's heading, pitch and roll composed with the sensor's azimuth,
  elevation and roll relative to it. Its roll comes from those angles, its fields of view from the packet.
- **Between packets** (`klvCameraAt`), the camera is interpolated at the video's time; the packets are often a few a
  second, sometimes seconds apart.

The three functions are isard's Rust (`isard-layers::imagery::klv`), the same reading natively and on the web: they
compile the imagery module the first time (embedded in the package, apart from the map module so that a map that shows
no video does not compile them), the packets and cameras crossing as JSON. A video given its metadata hands its bytes
to the engine once, which reads the packets with the same code and takes each frame's camera from them at the video's
time, aimed at the relief it has loaded: nothing crosses per frame but the time. `getPackets` asks the engine for the
packets as JSON at each call: keep them once there.

Browsers do not play MPEG-TS: the video plays as an MP4 (or an HLS stream) of the same frames, the metadata read from
the original stream or a file of its packets. [Example](../examples/drone-video).

## Photos

A photo thrown from the camera that took it, as a video from a camera: an oblique aerial photo, a terrestrial one, a
historical survey laid over today's model.

::: code-group

```ts [TypeScript]
const photo = map.addProjectedImage({
  image: 'https://example.org/front.jpg', // or an <img>, a file (Blob), an ImageBitmap
  camera: { position: [2.351269, 48.856956], height: 1.6, direction: 119, tilt: 26.5, fov: 43, range: 300 },
});

photo.setCamera({ ...camera, tilt: 27 }); // its pose fitted
photo.remove();
```

```python [Python]
m.add_projected_image(
    image="https://example.org/front.jpg",
    camera={"position": [2.351269, 48.856956], "height": 1.6, "direction": 119, "tilt": 26.5, "fov": 43, "range": 300},
)
```

:::

It resolves once the photo is read: its orientation (EXIF) applied, shrunk to 8192 pixels a side at most (the textures
every GPU takes), its mipmaps made so that it does not shimmer seen from far. Several photos are laid in the order they
were added, the last over the others. The camera is a pinhole (`fov`, `verticalFov`): a lens's distortion is not
corrected. [Example](../examples/projected-image).

## On a quad

A video laid on four corners in space instead: a screen standing in a square, a billboard, a façade. It is drawn with
the scene, hidden behind what stands before it, seen from both sides.

::: code-group

```ts [TypeScript]
const screen = map.addVideo({
  video: 'https://example.org/show.mp4',
  // From the image's top left, clockwise: longitude, latitude, metres above the ground under the quad's middle
  corners: [
    [2.3514, 48.856922, 11],
    [2.3514, 48.856778, 11],
    [2.3514, 48.856778, 2],
    [2.3514, 48.856922, 2],
  ],
});

screen.setCorners(corners); // moved
screen.setCamera(camera); // thrown from a camera instead
```

```python [Python]
m.add_video(
    video="https://example.org/show.mp4",
    corners=[[2.3514, 48.856922, 11], [2.3514, 48.856778, 11], [2.3514, 48.856778, 2], [2.3514, 48.856922, 2]],
)
```

:::

The corners lie in a plane: a rectangle, or a quad the image is laid on in perspective (a rectangle seen at an angle,
drawn as a trapezoid); their heights are measured from the ground under the quad's middle, so that it stays flat on
relief. A quad costs the pixels it covers, no pass of its own.
