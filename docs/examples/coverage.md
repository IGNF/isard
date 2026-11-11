# A radar's coverage

From the Croix de Chamrousse (2253 m), on its summit, a radar (the white mark) 15 m up covering 40 km all round: where an aircraft flying at 1500,
2500 or 4000 m over the valley of Grenoble is seen (green), and where the relief hides it (red), over the IGN relief
(RGE ALTI). The altitude is chosen in the panel, and an aircraft flies up the Grésivaudan and back at it: a model
along a path (`addModels` with `altitudeReference: 'sea'`), drawn 120 times its size to be seen from afar, the map's
clock played 20 times as fast. Where it crosses red, the radar loses it.

It is a viewshed (`map.setViewshed`) with an `altitude`: the scene is drawn from the radar into a depth cube, as for
any observer, but the screen's pixels are not compared at the surface they show. The camera's ray through each pixel
is met with the plane of that altitude (on the globe, the sphere of the Earth's radius plus that altitude), where it
lies in front of the scene, and that point is compared with the radar's depths: seen if nothing stands between them.
The tint is laid on what is under that point, so the coverage reads on the map. Where the relief rises over the
altitude, nothing is tinted: an aircraft there would be in the rock.

**In space**, the panel's last button: the volume the radar covers (`volume: true`), seen from farther out. The
camera's ray through each pixel is marched through the radar's sphere of reach up to the scene, each step within the
radar's angles compared with its depths as the altitude's point is: the space it sees is a green haze, what the relief
hides of it a fainter red one, and the sphere's shell is lit where the ray enters it, so that the dome reads in 3D.
The relief is tinted under it as for any observer. It costs a pass over the screen of 40 steps a pixel, beside the
six faces of the depth cube that any viewshed draws.

The radar's settings bound it as they bound an observer: `range`, the azimuths (`direction`, `fov`) and the elevations
(`tilt`, `verticalFov`). Its height is over the relief as drawn there, measured by the engine, not the relief's
averaged copy: on a summit, the copy is lower than the rock drawn. The relief within its range is loaded for it, finer
near it, wherever the camera looks: the radar off screen, its summit is drawn round it as finely as when it is in view.
Here it is in view, marked on its summit (a disc and its name: `addCircles` and `addSymbols` on its point).

<LiveExample slug="coverage" react height="560px" />

<ExampleCalls slug="coverage" />

::: code-group

<<< @/../examples/coverage/main.ts [TypeScript]

<<< @/../examples/react/coverage/main.tsx [React]

<<< @/../examples/python/coverage.py [Python]

<<< @/../examples/react-native/coverage/main.tsx [React Native]

<<< @/../examples/element/coverage/index.html [Web component]

<<< @/../examples/element/coverage/main.ts [Web component (script)]

<<< @/../examples/shared/coverage.ts [The radar]

:::
