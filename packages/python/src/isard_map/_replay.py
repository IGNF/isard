"""The calls sent again to each new view of a map (a cell run again, the page reloaded), which makes its map anew: those
that bring it to where the map is now, not every call since the widget was made. A call is left out only when a later
one undoes all it did; in doubt it is kept."""

from __future__ import annotations

from collections import Counter, defaultdict
from collections.abc import Callable, Iterator
from typing import Any

from ._js import GEOJSON

Message = dict[str, Any]

#: A camera's parts
CAMERA = {"center", "zoom", "pitch", "bearing"}
#: The street-level eye's
EYE = {"lonLat", "height", "bearing", "pitch", "fov"}
#: What a camera call given all of a camera's parts sets: the street-level view left too
ALL = {*CAMERA, *(f"eye.{part}" for part in EYE), "no eye"}
#: The map's methods that place its camera
CAMERA_CALLS = {"setCamera", "easeTo", "flyTo", "fitBounds", "setFirstPerson"}
#: Setters that make layers other calls may ask the map for
MAKES_LAYERS = {"setSpec", "setBasemap"}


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


def placed(message: Message) -> set[str]:
    """What a camera call sets of the camera, the rest left as it was"""
    args = message["args"]
    given = args[0] if args else None
    if message["method"] == "setFirstPerson":
        return {f"eye.{part}" for part in given} if given else {"no eye"}
    if message["method"] == "fitBounds":
        options = args[1] if len(args) > 1 and args[1] else {}
        parts = {"center", "zoom", *(CAMERA & options.keys())}
    else:
        parts = CAMERA & (given or {}).keys()
    return ALL if parts == CAMERA else parts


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
        self._uses: Counter[str] = Counter()

    @property
    def messages(self) -> list[Message]:
        return list(self._calls.values())

    def add(self, message: Message) -> None:
        """Keeps a call, those it replaces left out"""
        key = self._key(message)
        if key:
            for id in list(self._setters[key]):
                old = self._calls[id]
                if self._replaces(message, old) and self._free(old):
                    self._drop(id)
            self._setters[key].append(message["id"])
        self._calls[message["id"]] = message
        self._uses.update(self._used(message))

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
        within = Counter(used for message in calls for used in self._used(message))
        if any(self._uses[used] > within[used] for used in gone):
            return None

        for message in calls:
            self._drop(message["id"])
        return gone

    def _key(self, message: Message) -> tuple[Any, ...] | None:
        """What a setter sets: calls of the same key may replace one another; none for any other call"""
        target, method = message.get("target", "map"), message["method"]
        if target == "map" and method in CAMERA_CALLS and not message.get("access"):
            return ("camera",)
        if message.get("access") == "set" or (
            not message.get("access")
            and not message.get("construct")
            and method.startswith("set")
            and method not in MAKES_LAYERS
        ):
            return (target, method, message.get("access"))
        return None

    @staticmethod
    def _replaces(new: Message, old: Message) -> bool:
        if new["method"] in CAMERA_CALLS and new.get("target", "map") == "map":
            return placed(new) >= placed(old)
        if new["kind"] == "call":
            # A map's setter: one value, none given taking it away
            return covers(next(iter(new["args"]), None), next(iter(old["args"]), None))
        if len(new["args"]) != len(old["args"]):
            return False
        if not new["args"] or new.get("access"):
            return True
        # Before its value, what a setter sets (a layer and a property's name)
        return new["args"][:-1] == old["args"][:-1] and covers(new["args"][-1], old["args"][-1])

    def _free(self, message: Message) -> bool:
        """Whether nothing needs a call but for what it sets: no other call nor the notebook the object it gave, no
        function its answer"""
        handle = message.get("handle")
        return not self._awaited(message["id"]) and (handle is None or not (self._uses[handle] or self._held(handle)))

    @staticmethod
    def _used(message: Message) -> set[str]:
        return {message.get("target", "map"), *handles_in(message["args"])}

    def _drop(self, id: int) -> None:
        message = self._calls.pop(id)
        key = self._key(message)
        if key:
            self._setters[key].remove(id)
            if not self._setters[key]:
                del self._setters[key]
        for handle in self._used(message):
            self._uses[handle] -= 1
            if not self._uses[handle]:
                del self._uses[handle]
