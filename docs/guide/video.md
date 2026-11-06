# Videos in the scene

A video thrown onto the scene from the camera that filmed it, as it saw it: a street camera's stream on the buildings
it sees, a drone's video on the relief, a projector's show on a building's front. It lies on the relief, the 3D Tiles,
the extrusions and the models within the camera's angles of view and range, and is hidden where the camera does not
see: what stands before it in the camera's view keeps it off what lies behind.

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
