import type { StageSettings } from '@armillary/protocol';
import generated from './cast.json' with { type: 'json' };

/** The parts of the day the casting distinguishes, in the order of the chances. */
export const HOURS = ['Day', 'Twilight', 'Night'] as const;
export type Hours = (typeof HOURS)[number];
type Colour = readonly [number, number, number];
export interface Frame {
  /** Rows of pixels in the characters of the tones, `.` for none. */
  Rows: readonly string[];
  /** A detailed drawing has rows of a quarter of a cell; another, of half a cell. */
  Detailed: boolean;
  Seconds: number;
}
export interface Figure {
  Name: string;
  Place: string;
  Motion: string;
  Time: string;
  Group: string;
  Festival: string | null;
  /** What the casting gives the figure by day, in the twilight and by night, on the days of its festival if it has one. */
  Weights: readonly number[];
  /** The group of which one member at most is on the stage, with the chance that none is. */
  Slot: { Members: readonly string[]; None: number } | null;
  WithoutTree: boolean;
  WithTree: boolean;
  Frames: readonly Frame[];
}
export interface Cast {
  SceneSeconds: number;
  Limits: { MaxObjects: number; EmptyPercent: number; MostObjects: number; MostPercent: number };
  Skies: Record<Hours, Colour>;
  Line: Colour;
  Dimming: { AirShare: number; NightShare: number; LightFrom: number };
  Witch: { Halloween: number; Walpurgis: number };
  Tree: string;
  Tones: readonly { Pixel: string; Colour: Colour; Light: boolean }[];
  Figures: readonly Figure[];
  Samples: readonly {
    Without: readonly string[];
    Chances: Record<string, readonly number[]>;
    Witch: { Halloween: number; Walpurgis: number };
  }[];
}
/** The cast of the client release this page was built with, written by the client's own casting. */
export const cast = generated as unknown as Cast;

/** The three settings of the stage a page edits. */
export type Draft = Pick<StageSettings, 'Without' | 'MaxObjects' | 'EmptyPercent'>;

function named(all: Cast, name: string): Figure | undefined {
  return all.Figures.find((figure) => figure.Name === name);
}

function chance(all: Cast, figure: Figure, hours: number, away: ReadonlySet<string>): number {
  if (away.has(figure.Name)) return 0;
  const weight = figure.Weights[hours] ?? 0;
  let value = weight;
  if (figure.Slot) {
    let together = 0;
    for (const member of figure.Slot.Members)
      if (!away.has(member)) together += named(all, member)?.Weights[hours] ?? 0;
    value = together > 0 ? ((1 - figure.Slot.None) * weight) / together : 0;
  }
  const tree = named(all, all.Tree);
  if (tree && figure.WithoutTree) value *= away.has(tree.Name) ? 1 : 1 - (tree.Weights[hours] ?? 0);
  if (tree && figure.WithTree) value *= chance(all, tree, hours, away);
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
export function witchChances(all: Cast, away: ReadonlySet<string>): { Halloween: number; Walpurgis: number } {
  return away.has('Witch') ? { Halloween: 0, Walpurgis: 0 } : all.Witch;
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
    ...all.Figures.map((figure) => figure.Name).filter((known) => away.has(known)),
    ...unknownNames(all, without),
  ];
}

export function sameDraft(one: Draft, other: Draft): boolean {
  return (
    one.MaxObjects === other.MaxObjects &&
    one.EmptyPercent === other.EmptyPercent &&
    one.Without.length === other.Without.length &&
    one.Without.every((name) => other.Without.includes(name))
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
  const tone = all.Tones.find((known) => known.Pixel === pixel);
  if (!tone) return null;
  const { AirShare: airShare, NightShare: nightShare, LightFrom: lightFrom } = all.Dimming;
  const light = Math.min(1, (back[0] + back[1] + back[2]) / 3 / lightFrom);
  const share = nightShare + (1 - nightShare) * light;
  const parts = tone.Light ? [...tone.Colour] : mixed(tone.Colour, back, airShare).map((part) => part * share);
  return `rgb(${parts.map((part) => Math.floor(part)).join(' ')})`;
}
