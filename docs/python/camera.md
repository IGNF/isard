# Camera and clicks

```python
m.fly_to(center=(2.2945, 48.8584), zoom=16.5, pitch=60, bearing=-20, duration=3000)
m.ease_to(zoom=17)
m.set_camera(bearing=45)
m.camera        # where the map stopped last: {"center": [...], "zoom": ..., "pitch": ..., "bearing": ...}
```

`fly_to` zooms out on its way, `ease_to` moves in a straight line, `set_camera` jumps; `duration` in milliseconds.
`m.camera` follows the map as the user moves it (a trait: `m.observe(callback, names="camera")` hears each stop).

```python
picked = []
m.on_click(picked.append)    # {"point": [x, y], "lon_lat": [lon, lat], "feature": {"layer": id, "properties": {...}}}
```

`feature` is there when one of the layers is under the click: its layer's id and its properties.
