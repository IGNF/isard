# Examples

Live maps, each with its code: in TypeScript, and most in React, Python, React Native and as a web component. Change
one in the [sandbox](../sandbox): its TypeScript, React, web component or Python in an editor that knows isard's types,
run beside it (Python in the browser, through Pyodide), shared by a link.

<ExampleGallery />

## About the examples

Each example is a page of `examples/` in the repository: an `index.html` and its `main.ts`, importing `isard` as an
application does. Most are also written in React, Python (the notebook widget), React Native and as a web component:
each page runs it live and shows every version, a tab each (the one you pick stays picked from page to page), and opens
the TypeScript, React and web component ones in StackBlitz, to change them in the browser. The basemap is
OpenFreeMap's (OpenStreetMap data); the French examples take the IGN's data from the Géoplateforme, the Moon's and
Mars's come from NASA, no key needed.

Each example's page says whether it needs another library than isard, and shows a small diagram of what it calls:
its script's functions, the modules and workers they load, the services its data comes from. Most need isard alone;
the [IFC examples](./ifc) download web-ifc when they run, [Space Shuttle Discovery](./smithsonian) Google's Draco decoder, and
[three.js](./threejs) bundles three.js with its script.

`?renderer=webgl2` in an example's address (its full page) draws its maps through the WebGL2 fallback, `?renderer=webgpu`
through WebGPU: the two compared where one misbehaves (a browser, a driver). The diagnostics page (`live/diagnostics/` on this site) shows what
a browser gives isard.

## Mobile apps

| | |
|---|---|
| [Places (React Native)](../mobile/react-native/) | places of Paris over the map in an app's WebView, the place tapped named in a native sheet, a button per place flying to it |
| [My location (React Native)](../mobile/react-native/location) | the phone's position from `expo-location`, a dot within the circle of its accuracy, a button following it |
