/** The globe example's bodies: the Earth with its basemap, the Moon and Mars with a mosaic of NASA's Trek */
import type { CelestialBody } from 'isard';

export interface Body {
  body: CelestialBody;
  name: string;
  text: string;
  /** Longitude facing the camera at first */
  lon: number;
  /** An equirectangular mosaic from NASA's Trek, for the bodies without a basemap */
  mosaic?: { url: string; maxZoom: number; attribution: string };
}

/** The Earth, the first */
export const EARTH: Body = {
  body: 'earth',
  name: 'The Earth',
  text: 'The Earth turning in its atmosphere. Click anywhere to fly there: the globe turns into Web Mercator as you zoom in.',
  lon: 2.5,
};

export const BODIES: Body[] = [
  EARTH,
  {
    body: 'moon',
    name: 'The Moon',
    text: "The LRO mosaic on a globe of the Moon's radius, no atmosphere around it. Click anywhere to fly there.",
    lon: 5,
    mosaic: {
      url: 'https://trek.nasa.gov/tiles/Moon/EQ/LRO_WAC_Mosaic_Global_303ppd_v02/1.0.0/default/default028mm/{z}/{y}/{x}.jpg',
      maxZoom: 8,
      attribution:
        '<a href="https://trek.nasa.gov/moon/">NASA Moon Trek</a>: LRO WAC mosaic, NASA/GSFC/Arizona State University',
    },
  },
  {
    body: 'mars',
    name: 'Mars',
    text: 'The Viking colour mosaic on a globe of Mars, in its thin dusty halo. Click anywhere to fly there.',
    lon: -80,
    mosaic: {
      url: 'https://trek.nasa.gov/tiles/Mars/EQ/Mars_Viking_MDIM21_ClrMosaic_global_232m/1.0.0/default/default028mm/{z}/{y}/{x}.jpg',
      maxZoom: 7,
      attribution:
        '<a href="https://trek.nasa.gov/mars/">NASA Mars Trek</a>: Viking MDIM 2.1 colour mosaic, NASA/JPL-Caltech/USGS',
    },
  },
];

/** Where the camera starts on a body */
export const cameraOf = ({ body, lon }: Body): { center: [number, number]; zoom: number } => ({
  center: [lon, body === 'earth' ? 30 : 0],
  zoom: body === 'earth' ? 1.4 : 1.2,
});

/** How far down a click flies on a body */
export const flightZoom = ({ body }: Body): number => (body === 'earth' ? 12 : 6);
