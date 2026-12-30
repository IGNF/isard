# Panoramas and the street-level view

## Panoramas

Oriented images of a vehicle's cameras around each of its positions (Stereopolis, the iTowns immersive examples),
projected onto the scene around the panorama shown:

```ts
const panoramas = map.addPanoramas({
  url: 'https://…/{cameraId}-{panoId}.jpg', // an image of a camera at a panorama
  orientationsUrl: 'https://…/panoramas.geojson', // positions and attitudes
  calibrationUrl: 'https://…/cameras.json', // the cameras
  backgroundDistance: 1200, // metres of the backdrop sphere
});
await panoramas.ready;
await panoramas.show(panoramas.nearest([2.3348, 48.8506])?.index ?? 0);
```

- **Positions** (`orientationsUrl`): GeoJSON points, Lambert-93 by default (or the CRS of the file's `crs` member,
  or `crs`), altitudes above the geoid (NGF-IGN69) raised by the French geoid onto the IGN relief (`geoid: false` for
  heights above the ellipsoid); each with its `id` and the vehicle's `heading`, `pitch`, `roll` in degrees, in the
  CRS's grid (turned by its meridian convergence there, `gridNorth`). `isard attitudes` prepares such a file once,
  in longitudes and latitudes, its attitudes against the true north and its heights above the ellipsoid
  ([data prepared before the map](./prepare#panoramas)).
- **Cameras** (`calibrationUrl`): a JSON array, iTowns' format: each camera's `id`, `rotation` (row-major, from the
  panorama's frame to the camera's: x right, y down, z forward) and `position` in the panorama's frame (metres),
  `projection` (its intrinsics), `size`, and MicMac's radial `distortion` (`pps`, `poly357`, `limit`).
- **Images** (`url`): `{cameraId}` and `{panoId}` replaced. Images smaller than their calibration (a reduced set) are
  read as well.

Each pixel of the scene drawn (relief, buildings, 3D Tiles, models) is taken into each camera of the panorama shown
and colored by its image there, the cameras blended toward their borders; beyond `backgroundDistance` and where
nothing is drawn (the sky), the pixel is taken on a sphere of that radius around the panorama. The geometry the
images fall on is the map's own: buildings raised from the BD TOPO, a photomesh, the relief. Seen from above, a
panorama colors the street around it only (40 metres), its backdrop shown at street level.

`panoramas.list` gives each panorama (`index`, `id`, `lonLat`, `height`, `heading`), `current` the one shown,
`hide()` hides it. The requests go through `setRequestHeaders` like the others (a private source).

## The street-level view

```ts
await panoramas.enter({ near: [2.3348, 48.8506] }); // the eye on a panorama
panoramas.exit(); // back to the camera turning around a point
```

`enter` puts the eye at the panorama's cameras: the drag turns it, the wheel walks to the nearest panorama ahead
(or behind), a click on the ground goes to the panorama nearest to the point clicked, Z and S (or Page Up and Page Down) to the next
and the previous ones, `go(index)` from the page. `exit` gives the camera back above where the eye stood, facing the
same way.

Without panoramas, the camera itself goes to street level:

```ts
map.setFirstPerson({ lonLat: [2.3431, 48.8862], height: 1.7, bearing: 180, pitch: 90, fov: 75 });
map.getFirstPerson(); // the eye, while there is one
map.setFirstPerson(undefined);
```

`pitch` runs from straight down (0) through level (90) to straight up (180). The drag turns the eye, the arrows too;
`setCamera` turns the camera around a point again.

<LiveExample slug="panoramas" height="520px" />

## Panoramax

[Panoramax](https://panoramax.fr) is the open street-level imagery of the IGN and OpenStreetMap France: photos from
cars, bikes and walkers, flat or 360°, under open licences. Its sequences and photos are vector tiles with their own
MapLibre style, drawn as any style over the 3D map; a photo's data comes from its STAC API, and the photo stands
where it was taken, facing its way:

```ts
import { panoramaxPhoto, panoramaxPicture, panoramaxStyle } from 'isard';

const photos = map.vectorTiles({ style: panoramaxStyle() }).vectors(); // its sequences and a dot at each photo
map.on('click', async ({ point }) => {
  const feature = (await map.pickFeature(point, { layers: [photos], radius: 4 }))?.feature;
  // A photo's dot (the sequences have ids of their own)
  const id = feature && 'layer' in feature && feature.layer === 'geovisio_pictures' ? feature.properties?.id : undefined;

  if (typeof id !== 'string') return;

  const picture = await panoramaxPicture(id); // where, when, its heading, its images, its producer and licence
  await map.addPhoto(panoramaxPhoto(picture));
});
```

`addPhoto` takes any photo (`url` or `data`: a JPEG or a PNG) with where it was taken (`lonLat`, `height` of its
camera above the ground, 2 m by default) and the way it looked (`heading`). A flat photo stands on a frame `distance`
ahead (15 m by default) across its field of view (`fov`); a 360° photo (`projection: 'equirectangular'`, its middle at
`heading`) on a band round its camera, `span` degrees wide (120 by default). Each pixel lies where the camera saw it:
from its place (`setFirstPerson` at its `lonLat` and `heading`), the photo lies over the buildings it shows, and
`setSwipe` with its layer shows the photo on one side and the 3D map on the other. `panoramaxPicture` gives the
photos before and after it in its sequence (`previous`, `next`). Panoramax's API answers any page; another instance
than the IGN's is given as `api` (`panoramaxStyle(api)`, `panoramaxPicture(id, api)`).

Its photos and sequences are filtered by date or kind with `setFilter`, MapLibre's: the vector tiles give each photo its
`type` (`flat` or `equirectangular`) and the time it was taken, `ts`, each sequence its `type` and its `date` (the
style lists them, `metadata['panoramax:fields']`). Dates are ISO texts, compared in their order:

```ts
await photos.ready; // the style loaded

// The 360° photos taken since 2024, and their sequences
const is360 = ['==', ['get', 'type'], 'equirectangular'];

photos.setFilter('geovisio_pictures', ['all', is360, ['>=', ['get', 'ts'], '2024-01-01']]);
photos.setFilter('geovisio_sequences', ['all', is360, ['>=', ['get', 'date'], '2024-01-01']]);
photos.setFilter('geovisio_pictures', null); // every photo again
```

The density shown far away (`geovisio_grid`) counts every photo, whatever these filters.

### 360° photos at street level

A 360° photo (an equirectangular image) is a panorama of one camera that sees all round: `addPanoramas({ photos })`
takes a list of them, each where it was taken (`lonLat`, its camera `height` above the ground, 2.5 m by default) and
the way its middle faces (`heading`), projected onto the scene around as a vehicle's cameras are, and walked along in
their order (`enter`: the wheel, Z and S). Panoramax's sequences give theirs:

```ts
// Its photos in their order from its STAC API, around this one: a survey car's day is thousands of photos
const pictures = await panoramaxSequence(picture.sequence, { around: picture.id, max: 600 });
const walk = map.addPanoramas({ photos: panoramaxPanoramas(pictures), backgroundDistance: 300 });
await walk.enter({ index: walk.list.findIndex((p) => p.id === picture.id) });
```

`panoramaxPanoramas` keeps the sequence's 360° photos, their images of 2048 pixels across. `panoramaxSequence` reads
2000 photos at most (`max`), from the sequence's first, or half before and half after the photo `around`.

<LiveExample slug="panoramax-360" height="520px" />
