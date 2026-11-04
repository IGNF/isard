"""The performance report of a map (`map.report()`): the Lille photomesh over the IGN orthophoto, turning slowly, a
report recorded for a few seconds, its frames, GPU time by layer, servers and causes of slowness printed (each with
what to do)."""

from isard_map import Map

PHOTOMESH = "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json"

m = Map(center=(3.0635, 50.6366), zoom=17, pitch=55, bearing=30, basemap="ign-ortho", projection="mercator")
m.add_tiles3d(PHOTOMESH, max_screen_space_error=8)
m.ease_to({"bearing": 390}, {"duration": 120_000})


def show(report):
    print(f"Held back by {report['limit']['by']}: {report['limit']['message']}")
    frames = report["frames"]
    print(f"{frames['fps']} frames a second, {frames['cpuMs']['median']} ms of engine a frame ({report['renderer']})")
    for part in report.get("gpu", {}).get("parts", [])[:4]:
        print(f"GPU {part['part']}: {part['ms']} ms")
    for host in report["requests"]["hosts"][:3]:
        print(f"{host['host']}: {host['requests']} requests, {host['ms']['median']:.0f} ms median")
    for cause in report["causes"]:
        print(f"{cause['severity']}: {cause['message']}. {cause['remedy']}")


m.report({"seconds": 4}, then=show)
m
