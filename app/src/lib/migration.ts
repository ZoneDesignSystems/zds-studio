import type { Feature, FeatureCollection } from 'geojson';
import type { Flow, Migration } from './api';

/** What migration puts on the map. Areas and zones are both called places. */
export interface Overlay {
  /** Place of each area. */
  zone_of: number[];
  /** Whether places are zones, not areas. */
  zones: boolean;
  /** Colour of each place. */
  shades: string[];
  flows: Flow[];
  middle: number[];
  /** The place whose flows these are, if only one. */
  place: number | null;
  name: (place: number) => string;
  text: (place: number) => string;
}

/** Colours and limits for a choropleth. */
export interface Scale {
  /** Colours from the lowest class to the highest, with their limits. */
  classes: { colour: string; from: number; to: number }[];
  none: string;
  shade: (value: number | null) => string;
}

// One hue for sizes, light to dark on a light page and the reverse on a dark
// one, so that small values stay close to the page.
const sizes = { light: ['#cce3fd', '#9dc8f7', '#519ced', '#2370cd', '#0e3d7e'], dark: ['#0e3d7e', '#1b64be', '#338ced', '#84b9f3', '#cce3fd'] };
// Losses red and gains blue, with grey around 0.
const signed = {
  light: ['#b3262b', '#ec6d6a', '#f6bdb8', '#dcdfe3', '#b6d5f8', '#519ced', '#1757ac'],
  dark: ['#ff8f8c', '#c8484a', '#78302f', '#383838', '#0f4a96', '#257de0', '#84b9f3'],
};
const none = { light: '#c3c8ce', dark: '#59616b' };

/** Value that a share of the places stay below, rounded to be easy to read. */
const at = (sorted: number[], share: number) => Number(sorted[Math.min(sorted.length - 1, Math.floor(share * sorted.length))].toPrecision(2));

/** Classes with about equal numbers of places. Values below and above 0 get two hues. */
export function scaleFor(values: (number | null)[], theme: 'light' | 'dark'): Scale {
  const known = values.filter((v) => v !== null).sort((a, b) => a - b);
  const [low, high] = [known[0], known[known.length - 1]];
  let limits: number[] = [];
  let colours = sizes[theme];
  if (low < 0 && high > 0) {
    // The same limits on both sides, so that equal gains and losses look equal.
    const far = known.map(Math.abs).sort((a, b) => a - b);
    const [a, b, c] = [at(far, 1 / 7), at(far, 3 / 7), at(far, 5 / 7)];
    limits = [-c, -b, -a, a, b, c];
    colours = signed[theme];
  } else if (known.length) {
    limits = [0.2, 0.4, 0.6, 0.8].map((share) => at(known, share));
  }
  const classOf = (v: number) => limits.filter((limit) => v >= limit).length;
  const classes = known.length
    ? colours.map((colour, i) => ({ colour, from: i ? limits[i - 1] : low, to: i < limits.length ? limits[i] : high }))
        // Many equal values leave some classes empty.
        .filter((_, i) => known.some((v) => classOf(v) === i))
    : [];
  return { classes, none: none[theme], shade: (v) => (v === null ? none[theme] : colours[classOf(v)]) };
}

/** An arrow head that points up, with its middle at the centre of the image. */
export function arrowHead(colour: string, edge: string): ImageData {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 48;
  const c = canvas.getContext('2d')!;
  c.beginPath();
  c.moveTo(24, 5);
  c.lineTo(43, 41);
  c.lineTo(5, 41);
  c.closePath();
  c.lineWidth = 3;
  c.lineJoin = 'round';
  c.strokeStyle = edge;
  c.stroke();
  c.fillStyle = colour;
  c.fill();
  return c.getImageData(0, 0, 48, 48);
}

const mercator = (latitude: number) => (180 / Math.PI) * Math.log(Math.tan(Math.PI / 4 + (latitude * Math.PI) / 360));

/** Lines and heads for flows, as wide as their numbers of movers. */
export function flowLines({ flows, middle, place }: Overlay, centres: [number, number][]): { lines: FeatureCollection; heads: FeatureCollection } {
  const lines: Feature[] = [];
  const heads: Feature[] = [];
  const most = flows.reduce((m, f) => Math.max(m, f[2]), 0);
  flows.forEach(([from, to, movers], id) => {
    const [a, b] = [centres[middle[from]], centres[middle[to]]];
    const width = Math.max(0.8, (5 * movers) / most);
    const way = place === null ? 'any' : to === place ? 'in' : 'out';
    const turn = (180 / Math.PI) * Math.atan2(b[0] - a[0], mercator(b[1]) - mercator(a[1]));
    const size = Math.max(0.32, (2.2 * width) / 19);
    lines.push({ type: 'Feature', id, properties: { width, way }, geometry: { type: 'LineString', coordinates: [a, b] } });
    // Offsets are in pixels of the image, and the line lies to its right.
    heads.push({ type: 'Feature', id, properties: { way, turn, size, shift: [(1 + width / 2) / size, 0] }, geometry: { type: 'Point', coordinates: b } });
  });
  return { lines: { type: 'FeatureCollection', features: lines }, heads: { type: 'FeatureCollection', features: heads } };
}

/** Indicators in groups, for reading. */
export const groups: [string, string[]][] = [
  ['How much', ['G_TFlows', 'G_CMI', 'G_MeanMF', 'G_MedMF', 'G_MaxMF', 'G_MinMF']],
  ['Effect on population', ['G_NM', 'G_NMR', 'G_MEI']],
  ['Distance', ['G_MeanMDBetween', 'G_MedMDBetween', 'G_MeanMDWithin', 'G_MedMDWithin', 'G_MeanMDAll', 'G_MedMDAll']],
  ['Spread', ['G_IoC', 'G_IoI', 'G_Theil', 'G_CoV']],
  ['Population', ['G_Pop', 'G_Area', 'G_PopD', 'G_MeanPopD']],
];

/** The indicator to map first: net migration, as a rate if there is a population. */
export const firstChoice = (found: Migration) => (found.wanted.population ? 'L_NMR' : 'L_NMB');
