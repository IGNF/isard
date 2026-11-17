"""A map in JSON in a notebook: the whole map described in one JSON file (its scene, its layers read by URL and colored
by an expression, its controls), given to `Map` as its options; `m.set_spec(…)` brings it to another description,
`m.to_spec()` gives it back."""

import json
import pathlib

from isard_map import Map

DESCRIPTION = json.loads((pathlib.Path(__file__).parent.parent / "shared" / "map-description.json").read_text())

m = Map(**DESCRIPTION)
m
