"""The calls sent again to each new view of a map (a cell run again, the page reloaded), which makes its map anew: those
that bring it to where the map is now, not every call since the widget was made. A call is left out only when a later
one sets again all it set, and no call between the two depends on it; in doubt it is kept."""

from __future__ import annotations

from collections import Counter, defaultdict
from collections.abc import Callable, Iterator
from itertools import takewhile
from typing import Any

from ._js import GEOJSON

Message = dict[str, Any]

#: A camera's parts
CAMERA = {"center", "zoom", "pitch", "bearing"}
#: The street-level eye's
EYE = {"lonLat", "height", "bearing", "pitch", "fov"}
#: What a camera call given all of a camera's parts sets: the street-level view left too
EVERY_CAMERA_PART = {*CAMERA, *(f"eye.{part}" for part in EYE), "no eye"}
#: The map's methods that place its camera
CAMERA_CALLS = {"setCamera", "easeTo", "flyTo", "fitBounds", "setFirstPerson"}
#: Of those, the ones that take time
ANIMATED = {"easeTo", "flyTo", "fitBounds"}
#: Setters always kept: those that make layers other calls may ask the map for, and the camera's limits, which move the
#: camera when they are set and hold it back afterwards (the next limit does not undo either)
ALWAYS_KEPT = {"setSpec", "setBasemap", "setMinZoom", "setMaxZoom", "setMaxPitch", "setProjection"}


def handles_in(value: Any) -> Iterator[str]:
    """The handles (`{ $handle }`) an argument refers to; none in GeoJSON, which is data"""
    if isinstance(value, dict):
        if "$handle" in value:
            yield value["$handle"]
        elif value.get("type") not in GEOJSON:
            for part in value.values():
                yield from handles_in(part)
    elif isinstance(value, list):
        for part in value:
            if isinstance(part, (dict, list)):
                yield from handles_in(part)


def covers(new: Any, old: Any) -> bool:
    """Whether a setter given `new` leaves nothing of what it was given before, `old`. Options may be only those that
    change (`set_style({"width": 2})`): new ones cover the former when they give each of them. Any other value (a
    number, a color, data, a reference) is the whole of what is set"""
    if not _options(new):
        return True
    if not _options(old):
        return False
    return all(key in new and covers(new[key], value) for key, value in old.items())


def _options(value: Any) -> bool:
    return isinstance(value, dict) and value.get("type") not in GEOJSON and not any(k.startswith("$") for k in value)


def camera_parts_set(message: Message) -> set[str]:
    """What a camera call is given of the camera. The rest is the camera's of the moment (a street-level eye's
    default)"""
    args = message["args"]
    given = args[0] if args else None
    if message["method"] == "setFirstPerson":
        return {f"eye.{part}" for part in given} if given else {"no eye"}
    if message["method"] == "fitBounds":
        options = args[1] if len(args) > 1 and args[1] else {}
        parts = {"center", "zoom", *(CAMERA & options.keys())}
    else:
        parts = CAMERA & (given or {}).keys()
    return EVERY_CAMERA_PART if parts == CAMERA else parts


def frames_as_seen(message: Message) -> bool:
    """Whether a call frames a box at the pitch or bearing the camera has then: its center and zoom depend on them"""
    return message["method"] == "fitBounds" and not {"pitch", "bearing"} <= camera_parts_set(message)


def at_once(message: Message) -> Message:
    """A camera call without its animation: the camera put where it led"""
    if message["method"] not in ANIMATED or message.get("target", "map") != "map":
        return message
    target, *rest = message["args"]
    options = rest[0] if rest and isinstance(rest[0], dict) else {}
    return {**message, "args": [target, {**options, "duration": 0}]}


class Replay:
    """The calls to send again, in order"""

    def __init__(self, held: Callable[[str], bool], awaited: Callable[[int], bool]) -> None:
        """`held`: whether the notebook still holds the object kept under a handle, which it may call later; `awaited`:
        whether a call's answer is still to come"""
        self._held = held
        self._awaited = awaited
        self._calls: dict[int, Message] = {}
        # The calls a later one may replace, by what they set
        self._setters: defaultdict[tuple[Any, ...], list[int]] = defaultdict(list)
        # How many of the calls kept refer to each handle
        self._handle_uses: Counter[str] = Counter()

    def messages(self, *, animated: bool) -> list[Message]:
        """The calls kept, in order. `animated`: the camera's moves played, for the map's first view; else made at once,
        for a view of a map already seen, whose moves are over. The next call would stop a move just begun, and take
        the parts of the camera it is not given from where the move started"""
        calls = list(self._calls.values())
        return calls if animated else [at_once(message) for message in calls]

    def add(self, message: Message) -> None:
        """Keeps a call, those it replaces left out"""
        key = self._key(message)
        if key:
            for id in list(self._setters[key]):
                old = self._calls[id]
                if self._replaces(message, old) and self._only_sets(old) and not self._read_since(old):
                    self._drop(id)
            self._setters[key].append(message["id"])
        self._calls[message["id"]] = message
        self._handle_uses.update(self._handles_of(message))

    def remove(self, handle: str) -> set[str] | None:
        """Leaves out a layer removed: the call that added it and those made on it or on what they gave. The handles
        gone with it, or none if it is to be removed in the new view too (not a layer the map added, or one another
        call refers to)"""
        added = next((m for m in self._calls.values() if m.get("handle") == handle), None)
        if not added or added["target"] != "map" or not added["method"].startswith(("add", "vectorTiles")):
            return None

        gone, calls = {handle}, [added]
        for message in self._calls.values():
            if message.get("target") in gone:
                gone.add(message["handle"])
                calls.append(message)
        if any(self._awaited(message["id"]) for message in calls):
            return None
        within = Counter(used for message in calls for used in self._handles_of(message))
        if any(self._handle_uses[used] > within[used] for used in gone):
            return None

        for message in calls:
            self._drop(message["id"])
        return gone

    def _key(self, message: Message) -> tuple[Any, ...] | None:
        """What a setter sets: calls of the same key may replace one another; none for any other call"""
        target, method, access = message.get("target", "map"), message["method"], message.get("access")
        if access == "set":
            return (target, method, access)
        if access or message.get("construct"):
            return None
        if target == "map" and method in CAMERA_CALLS:
            return ("camera",)
        if method.startswith("set") and method not in ALWAYS_KEPT:
            return (target, method, access)
        return None

    @staticmethod
    def _replaces(new: Message, old: Message) -> bool:
        if new["method"] in CAMERA_CALLS and new.get("target", "map") == "map":
            return camera_parts_set(new) >= camera_parts_set(old)
        if new["kind"] == "call":
            # A map's setter: one value, none given taking it away
            return covers(next(iter(new["args"]), None), next(iter(old["args"]), None))
        if len(new["args"]) != len(old["args"]):
            return False
        if not new["args"] or new.get("access"):
            return True
        # Before its value, what a setter sets (a layer and a property's name)
        return new["args"][:-1] == old["args"][:-1] and covers(new["args"][-1], old["args"][-1])

    def _read_since(self, old: Message) -> bool:
        """Whether a call made after `old` depends on what it set: for a camera call, a box framed from its angles"""
        if self._key(old) != ("camera",):
            return False
        since = takewhile(lambda message: message is not old, reversed(self._calls.values()))
        return any(frames_as_seen(message) for message in since if message.get("target", "map") == "map")

    def _only_sets(self, message: Message) -> bool:
        """Whether a call is needed for what it sets alone: no other call nor the notebook uses the object it gave, no
        function awaits its answer"""
        handle = message.get("handle")
        return not self._awaited(message["id"]) and (
            handle is None or not (self._handle_uses[handle] or self._held(handle))
        )

    @staticmethod
    def _handles_of(message: Message) -> set[str]:
        """The handles a call names: its target's and its arguments'"""
        return {message.get("target", "map"), *handles_in(message["args"])}

    def _drop(self, id: int) -> None:
        message = self._calls.pop(id)
        key = self._key(message)
        if key:
            self._setters[key].remove(id)
            if not self._setters[key]:
                del self._setters[key]
        for handle in self._handles_of(message):
            self._handle_uses[handle] -= 1
            if not self._handle_uses[handle]:
                del self._handle_uses[handle]
