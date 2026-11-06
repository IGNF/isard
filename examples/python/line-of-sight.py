"""Lines of sight: from the Aiguille du Midi (3842 m), whether the valley of Chamonix, the summits round it and
Courmayeur past the massif are seen (`add_line_of_sight`: the scene's depth drawn from the terrace looking at each
point), each line green up to the first surface in the way and red past it, on the IGN relief; what each measured
printed (`measure`)."""

from isard_map import Map

FROM = [6.88745, 45.87855, 2]  # the Aiguille du Midi's terrace, 2 m up
TARGETS = {
    "Chamonix, its church": [6.8694, 45.9237, 0],
    "Le Brévent": [6.8378, 45.9339, 0],
    "The Mont Blanc": [6.8652, 45.8326, 0],
    "Courmayeur": [6.9725, 45.7965, 0],
}

m = Map(center=(6.885, 45.885), zoom=12.2, pitch=62, bearing=200, basemap="ign-ortho", terrain={"model": "ign"})


def report(name):
    """What a line measured, printed"""
    return lambda result: print(
        f"{name}: {'seen' if result['visible'] else 'hidden'}, {result['distance'] / 1000:.1f} km"
    )


for name, to in TARGETS.items():
    m.js.add_line_of_sight({"from": FROM, "to": to}).measure(then=report(name))
m
