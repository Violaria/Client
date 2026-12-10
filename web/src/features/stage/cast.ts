import type { StageSettings } from '@armillary/protocol';
import generated from './cast.json' with { type: 'json' };

/** The parts of the day the casting distinguishes, in the order of the chances. */
export const HOURS = ['day', 'twilight', 'night'] as const;
export type Hours = (typeof HOURS)[number];
type Colour = readonly [number, number, number];
export interface Frame {
  /** Rows of pixels in the characters of the tones, `.` for none. */
  rows: readonly string[];
  /** A detailed drawing has rows of a quarter of a cell; another, of half a cell. */
  detailed: boolean;
  seconds: number;
}
export interface Figure {
  name: string;
  place: string;
  motion: string;
  time: string;
  group: string;
  festival: string | null;
  /** What the casting gives the figure by day, in the twilight and by night, on the days of its festival if it has one. */
  weights: readonly number[];
  /** The group of which one member at most is on the stage, with the chance that none is. */
  slot: { members: readonly string[]; none: number } | null;
  withoutTree: boolean;
  withTree: boolean;
  frames: readonly Frame[];
}
export interface Cast {
  sceneSeconds: number;
  limits: { maxObjects: number; emptyPercent: number; mostObjects: number; mostPercent: number };
  skies: Record<Hours, Colour>;
  line: Colour;
  dimming: { airShare: number; nightShare: number; lightFrom: number };
  witch: { halloween: number; walpurgis: number };
  tree: string;
  tones: readonly { pixel: string; colour: Colour; light: boolean }[];
  figures: readonly Figure[];
  samples: readonly {
    without: readonly string[];
    chances: Record<string, readonly number[]>;
    witch: { halloween: number; walpurgis: number };
  }[];
}
/** The cast of the client release this page was built with, written by the client's own casting. */
export const cast = generated as unknown as Cast;

/** The three settings of the stage a page edits. */
export type Draft = Pick<StageSettings, 'without' | 'maxObjects' | 'emptyPercent'>;

function named(all: Cast, name: string): Figure | undefined {
  return all.figures.find((figure) => figure.name === name);
}

function chance(all: Cast, figure: Figure, hours: number, away: ReadonlySet<string>): number {
  if (away.has(figure.name)) return 0;
  const weight = figure.weights[hours] ?? 0;
  let value = weight;
  if (figure.slot) {
    let together = 0;
    for (const member of figure.slot.members)
      if (!away.has(member)) together += named(all, member)?.weights[hours] ?? 0;
    value = together > 0 ? ((1 - figure.slot.none) * weight) / together : 0;
  }
  const tree = named(all, all.tree);
  if (tree && figure.withoutTree) value *= away.has(tree.name) ? 1 : 1 - (tree.weights[hours] ?? 0);
  if (tree && figure.withTree) value *= chance(all, tree, hours, away);
  return value;
}

/**
 * The chances that a figure is a candidate by day, in the twilight and by night, with the figures `away` kept away:
 * a member of a group shares the group's chance with the members that stay.
 */
export function chances(all: Cast, figure: Figure, away: ReadonlySet<string>): number[] {
  return HOURS.map((_, hours) => chance(all, figure, hours, away));
}

/** The chances of the witch on her two festivals. */
export function witchChances(all: Cast, away: ReadonlySet<string>): { halloween: number; walpurgis: number } {
  return away.has('witch') ? { halloween: 0, walpurgis: 0 } : all.witch;
}

/** The names of `without` this cast does not have. */
export function unknownNames(all: Cast, without: readonly string[]): string[] {
  return without.filter((name) => !named(all, name));
}

/** The settings with one figure enabled or kept away: the cast's names in its order, then the names it does not have. */
export function switched(all: Cast, without: readonly string[], name: string, enabled: boolean): string[] {
  const away = new Set(without);
  if (enabled) away.delete(name);
  else away.add(name);
  return [
    ...all.figures.map((figure) => figure.name).filter((known) => away.has(known)),
    ...unknownNames(all, without),
  ];
}

export function sameDraft(one: Draft, other: Draft): boolean {
  return (
    one.maxObjects === other.maxObjects &&
    one.emptyPercent === other.emptyPercent &&
    one.without.length === other.without.length &&
    one.without.every((name) => other.without.includes(name))
  );
}

function mixed(from: Colour, to: Colour, share: number): number[] {
  return from.map((part, index) => part + ((to[index] ?? 0) - part) * share);
}

/**
 * The colour of a figure's pixel before the sky `back`: a light keeps its colour; another takes a little of the air
 * and is dimmer the darker the sky is, as the client colours it.
 */
export function toned(all: Cast, pixel: string, back: Colour): string | null {
  const tone = all.tones.find((known) => known.pixel === pixel);
  if (!tone) return null;
  const { airShare, nightShare, lightFrom } = all.dimming;
  const light = Math.min(1, (back[0] + back[1] + back[2]) / 3 / lightFrom);
  const share = nightShare + (1 - nightShare) * light;
  const parts = tone.light ? [...tone.colour] : mixed(tone.colour, back, airShare).map((part) => part * share);
  return `rgb(${parts.map((part) => Math.floor(part)).join(' ')})`;
}
