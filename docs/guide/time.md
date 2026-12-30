# Time

A map has a clock: a time, set by hand or running at a speed over a range. The layers that follow it show that time:
a raster of a series (the orthophotos of several years, a model's hours), features and 3D Tiles by their dates (a city
as it grew), models along paths, the winds' hours, the sun.

::: code-group

```ts [TypeScript]
import { GeoMap } from 'isard';
import { TimeControl } from 'isard/ui';

const map = await GeoMap.create(container, { time: new Date('1950-01-01') });

map.addRaster({ url: 'https://…/{time}/{z}/{x}/{y}.png', time: { times: [new Date('1950-01-01'), new Date('2000-01-01')] } });
map.addExtrusions({ data: buildings, time: { start: 'built', end: 'demolished' } });
map.addControl(new TimeControl({ range: [new Date('1950-01-01'), new Date('2026-01-01')], speed: 6e7 }), 'bottom-left');
map.play();
```

```python [Python]
m = Map(time=datetime(1950, 1, 1, tzinfo=UTC))
m.add_extrusions(buildings, time={"start": "built", "end": "demolished"})
m.add_control(m.new("TimeControl", range=[start, end], speed=6e7), "bottom-left")
m.play()
```

:::

## The clock

| | |
|---|---|
| `time` (option) | the map's time at its creation (default now) |
| `setTime(time)`, `getTime()` | the time, a `Date` or milliseconds since 1970; held within the range when there is one |
| `play({ speed, range, loop })` | runs the clock from its time: `speed` the map's milliseconds a millisecond of the page (3600: an hour a second), over `range` (from its start when the time is past it), starting again at the end unless `loop: false`; or through `steps` (irregular dates: a series of photos), each held `hold` ms of the page (default 1500) |
| `pause()`, `isPlaying()` | stops it where it is; whether it runs |
| `setClock(options)`, `getClock()` | its speed, range, looping and steps, without starting or stopping it |
| `'time'` event | `{ time, playing }`: the time changed (once a frame while it runs), or the clock started or stopped |

`TimeControl` shows the time, a button to run or stop the clock and a slider over its range (its `range`, `speed`,
`loop`, `steps` and `hold` set the clock's, `format` the label); given steps, the slider has a notch each. Steps suit a
series of irregular dates: at a speed, the years between two far ones would show nothing for long, then the close
ones would rush past ([A map in time](../examples/time-series)). In React, `onTime` on `<IsardMap>`, `time` a prop.

## Layers following it

- **Rasters** (`RasterOptions.time`): `{time}` in the URL is replaced by the time the layer shows, the latest of its
  `times` at or before the map's (without `times`, the map's time itself), as `format` gives it (default the day,
  `YYYY-MM-DD` in UTC: a WMTS's or WMS's `TIME`; or a year, a layer's name). When the map's time falls on another of its
  times, the layer's tiles of the time before stay drawn and are replaced one by one in place as those of the new time
  arrive: no hole, no flash.
- **Features** (`time` of `addLines`, `addFills`, `addCircles` and `addExtrusions`): each feature shown from the date in
  its `start` property, until the one in its `end` (excluded). A date is a year (up to 9999), milliseconds since 1970 or
  a date in text, its year first, in four digits (`'1889-03-31'`, `'1889/03/31'`, `'1889-03-31T12:00:00+01:00'`; UTC
  without a zone, a year before our era signed: `'-000044-03-15'`); a feature without one stands from always, or for
  ever. The features shown are a mask on the GPU, sent again only when it changes: running the clock costs a pass over
  the features' dates a frame.
- **3D Tiles** (`Tiles3dOptions.time`): the same, by the properties of each tile's features (their batch table, their
  metadata); a feature not standing is taken out of the frame, the shadows and the picking. A tile's features are
  colored again only when the time crosses one of their dates.
- **Models along paths** (`ModelInstance.path`): each instance between the points of its path at their times, turned
  along it ([Along paths](../layers/models#along-paths)); their animations too, with `animation: { clock: true }`
  ([Animations](../layers/models#animations)).
- **Winds** (`FlowOptions.clock`): the model's hours mixed at the map's time.
- **The sun** (`setSun({ clock: true })`): placed at the map's time over its center, its light and the night with it.

[Example](../examples/time-series): the IGN's orthophotos through the decades over Marne-la-Vallée.
