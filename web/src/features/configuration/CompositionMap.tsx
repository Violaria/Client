import { driverName, instanceName, instanceText, newestInstances } from './instanceName.ts';
import { nativeToolKey } from '../conversation/nativeTools.ts';
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { mapUsage } from './mapUsage.ts';
import { formatted } from '../gateway/billing.ts';
import type { GatewayHealthView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { send } from '../gateway/client.ts';
import type { Data } from './editor.ts';
import {
  armWidth,
  compose,
  targetKey,
  type Arm,
  type ArmKind,
  type Configs,
  type InstanceNode,
  type Reference,
  type Target,
  type ToolGroup,
} from './composition.ts';

/** The period the map counts gateway calls over. */
const WINDOW = 7 * 86_400_000;
const kindKeys = {
  model: 'mapModel',
  capability: 'mapCapability',
  knowledge: 'knowledgeTitle',
  sourceMemory: 'mapSourceMemory',
  memory: 'mapMemory',
  agent: 'mapAgent',
  workflow: 'mapWorkflow',
  skill: 'mapSkill',
  search: 'mapSearch',
  tools: 'mapTools',
  providerTools: 'mapProviderTools',
} as const satisfies Record<ArmKind, string>;
const groupKeys = {
  Files: 'mapToolsFiles',
  Execution: 'mapToolsExecution',
  Capabilities: 'mapToolsCapabilities',
  Memory: 'mapToolsMemory',
  Agents: 'mapToolsAgents',
  Schedule: 'mapToolsSchedule',
  Web: 'mapToolsWeb',
  Other: 'mapToolsOther',
} as const satisfies Record<ToolGroup, string>;

type Health = 'reachable' | 'unreachable' | 'untested';

/** Gateway calls per target in the window, and whether the read stopped at its limit. */
function useCalls(api: Api) {
  const [calls, setCalls] = useState<Awaited<ReturnType<typeof mapUsage>> | null>(null);
  useEffect(() => {
    if (!supports(api, 'ModelGatewayManagement')) return;
    const controller = new AbortController();
    setCalls(null);
    void mapUsage(api, WINDOW, controller.signal).then(
      (value) => {
        if (!controller.signal.aborted) setCalls(value);
      },
      () => {
        if (!controller.signal.aborted) setCalls(null);
      },
    );
    return () => controller.abort();
  }, [api]);
  return calls;
}

/** The last probe result of each shown instance, read without probing. */
function useHealth(api: Api, instances: InstanceNode[]) {
  const [health, setHealth] = useState<Record<string, Health>>({});
  const key = instances.map((n) => `${n.id}:${n.revision}`).join(',');
  useEffect(() => {
    if (!supports(api, 'ModelGatewayManagement')) return;
    const controller = new AbortController();
    void Promise.all(
      instances
        .filter((n) => n.revision > 0)
        .map((n) =>
          send<GatewayHealthView>(
            api,
            {
              operation: 'Health/Read',
              input: { Instance: { Id: n.id, Revision: n.revision } },
            },
            controller.signal,
          )
            .then((view): [string, Health] => [
              n.id,
              view.LastProbeOk === undefined ? 'untested' : view.LastProbeOk ? 'reachable' : 'unreachable',
            ])
            .catch((): [string, Health] => [n.id, 'untested']),
        ),
    ).then((pairs) => !controller.signal.aborted && setHealth(Object.fromEntries(pairs)));
    return () => {
      controller.abort();
    };
  }, [api, key]);
  return health;
}

type Point = [number, number];
function cubic(p: Point[], t: number): Point {
  const u = 1 - t;
  return [0, 1].map(
    (i) => u * u * u * p[0]![i]! + 3 * u * u * t * p[1]![i]! + 3 * u * t * t * p[2]![i]! + t * t * t * p[3]![i]!,
  ) as Point;
}
/** A tentacle from `from` to `to`: a curve drawn as a shape that tapers from `w0` to `w1` and bows by `bow`. */
function tentacle(from: Point, to: Point, w0: number, w1: number, bow: number): string {
  const drop = to[1] - from[1];
  return band([from, [from[0], from[1] + drop * 0.55], [to[0], to[1] - drop * 0.5], to], w0, w1, bow);
}
/** A cubic curve through the control points `p`, drawn as a shape that tapers from `w0` to `w1` and bows by `bow`. */
function band(p: Point[], w0: number, w1: number, bow = 0): string {
  const left: Point[] = [],
    right: Point[] = [];
  const steps = 32;
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const [x, y] = cubic(p, t);
    const [x2, y2] = cubic(p, Math.min(1, t + 0.01));
    const [x1, y1] = cubic(p, Math.max(0, t - 0.01));
    const len = Math.hypot(x2 - x1, y2 - y1) || 1;
    const nx = -(y2 - y1) / len,
      ny = (x2 - x1) / len;
    const shift = bow * Math.sin(Math.PI * t);
    const half = (w0 + (w1 - w0) * t) / 2;
    left.push([x + nx * (shift + half), y + ny * (shift + half)]);
    right.push([x + nx * (shift - half), y + ny * (shift - half)]);
  }
  const fmt = ([x, y]: Point) => `${x.toFixed(1)} ${y.toFixed(1)}`;
  return `M${left.map(fmt).join('L')}L${right.reverse().map(fmt).join('L')}Z`;
}
/** About how many pixels `text` takes at the map's 12 px type. */
function measure(text: string): number {
  let used = 0;
  for (let i = 0; i < text.length; i++) used += text.charCodeAt(i) > 0x2e80 ? 12 : 6.6;
  return used;
}
/** Shortens text to about `width` pixels at the map's 12 px type. */
function fit(text: string, width: number): string {
  let used = 0;
  for (let i = 0; i < text.length; i++) {
    used += text.charCodeAt(i) > 0x2e80 ? 12 : 6.6;
    if (used > width) return `${text.slice(0, Math.max(1, i - 1))}…`;
  }
  return text;
}

const BODY_SIZE = { width: 320, height: 84 };
/** The narrowest drawing in viewBox units; a narrower map scales the drawing down instead. */
const LEAST_WIDTH = 560;
/** Card geometry: the head with the card's title, then one line per entry. */
const HEAD = 30;
const LINE = 24;
const FOOT = 8;
const CARD_MIN = 150;
const CARD_MOST = 300;
/** Space between cards in a band, and between the wrapped rows of a band. */
const GAP_X = 24;
const GAP_Y = 32;
/** Instance chips on the shelves. */
const CHIP = { min: 120, most: 210, height: 42, gap: 10, pad: 10, label: 22 };
/** How far the map may be zoomed out and in. */
const ZOOM = { least: 0.4, most: 4, step: 1.25 };

type Size = { w: number; h: number };
type Box = Size & { x: number; y: number; row: number };
/** One entry of a card: what it shows, the focus it sets and the configuration it opens. */
interface Entry {
  key: string;
  text: string;
  detail?: string;
  focus: string;
  opens?: Reference;
  missing?: boolean;
  faint?: boolean;
  own?: boolean;
}
interface Card extends Size {
  key: string;
  /** The focus the head sets: a kind of part, or an instance. */
  focus: string;
  title: string;
  count?: number;
  /** The driver of an instance card, beside its name. */
  badge?: string;
  instance?: string;
  entries: Entry[];
}

/** Lays boxes out in centred rows no wider than `max`, in order; `centre` moves one box to the middle of the first row. */
function rowsOf(sizes: Size[], max: number, centre?: number): number[][] {
  const rows: number[][] = [];
  let row: number[] = [];
  let used = 0;
  sizes.forEach((size, i) => {
    if (row.length && used + GAP_X + size.w > max) {
      rows.push(row);
      row = [];
      used = 0;
    }
    used += (row.length ? GAP_X : 0) + size.w;
    row.push(i);
  });
  if (row.length) rows.push(row);
  const first = rows[0];
  if (centre !== undefined && first?.includes(centre)) {
    first.splice(first.indexOf(centre), 1);
    first.splice(Math.floor(first.length / 2), 0, centre);
  }
  return rows;
}
/**
 * Places the rows around the centre line `cx`, starting at `top`. Downward rows hang from their top edge;
 * upward rows stack from the bottom of the band, the first row lowest, each box standing on its row's base.
 */
function place(rows: number[][], sizes: Size[], cx: number, top: number, upward = false) {
  const heights = rows.map((row) => Math.max(...row.map((i) => sizes[i]!.h)));
  const height = heights.reduce((sum, h) => sum + h, 0) + GAP_Y * Math.max(rows.length - 1, 0);
  const boxes: Box[] = [];
  let edge = upward ? top + height : top;
  rows.forEach((row, r) => {
    const width = row.reduce((sum, i) => sum + sizes[i]!.w, 0) + GAP_X * (row.length - 1);
    let x = cx - width / 2;
    for (const i of row) {
      const size = sizes[i]!;
      boxes[i] = { ...size, x, y: upward ? edge - size.h : edge, row: r };
      x += size.w + GAP_X;
    }
    edge += (upward ? -1 : 1) * (heights[r]! + GAP_Y);
  });
  return { boxes, height, heights, top, upward };
}
type Band = ReturnType<typeof place>;
/**
 * A tentacle from `root` on the body to a card of `band`. A card behind the band's first row is reached through
 * the gap between two cards of that row nearest it, so that the tentacle passes no other card; `offset` keeps
 * tentacles sharing a gap apart.
 */
function routed(root: Point, box: Box, band: Band, lane: number | undefined, w0: number, w1: number): string {
  const sign = band.upward ? -1 : 1;
  const face = band.upward ? box.y + box.h : box.y;
  if (!box.row || lane === undefined) return tentacle(root, [box.x + box.w / 2, face], w0, w1, 0);
  const near = band.upward ? band.top + band.height : band.top;
  const far = near + sign * band.heights[0]!;
  const middle = w1;
  const end: Point = [Math.min(box.x + box.w - 16, Math.max(box.x + 16, lane)), face];
  return [
    tentacle(root, [lane, near - sign * 2], w0, middle, 0),
    band_([lane, near - sign * 2], [lane, far + sign * 4], middle),
    tentacle([lane, far + sign * 4], end, middle, w1, 0),
  ].join(' ');
}
const band_ = (from: Point, to: Point, width: number) =>
  band([from, [from[0], from[1] + (to[1] - from[1]) / 3], [to[0], to[1] - (to[1] - from[1]) / 3], to], width, width);
/** For each card behind the first row, the gap of the first row its tentacle passes through. */
function lanes(band: Band): (number | undefined)[] {
  const first = band.boxes.filter((b) => b.row === 0).sort((a, b) => a.x - b.x);
  if (!first.length) return [];
  const gaps = [
    first[0]!.x - GAP_X / 2,
    ...first.slice(1).map((b, i) => (first[i]!.x + first[i]!.w + b.x) / 2),
    first.at(-1)!.x + first.at(-1)!.w + GAP_X / 2,
  ];
  const chosen = band.boxes.map((box) =>
    box.row
      ? gaps.reduce((best, g) => (Math.abs(g - (box.x + box.w / 2)) < Math.abs(best - (box.x + box.w / 2)) ? g : best))
      : undefined,
  );
  // Tentacles through one gap stand side by side, in the order of the cards they reach.
  for (const gap of new Set(chosen)) {
    if (gap === undefined) continue;
    const sharing = band.boxes
      .map((box, i) => ({ box, i }))
      .filter(({ i }) => chosen[i] === gap)
      .sort((a, b) => a.box.x - b.box.x);
    sharing.forEach(({ i }, k) => (chosen[i] = gap + (k - (sharing.length - 1) / 2) * 7));
  }
  return chosen;
}
const cardHeight = (entries: number) => HEAD + entries * LINE + FOOT;
const cardWidth = (title: string, count: number | undefined, entries: Entry[]) =>
  Math.min(
    CARD_MOST,
    Math.max(
      CARD_MIN,
      measure(title) + 40 + (count ? 28 : 0),
      ...entries.map((e) => measure(e.text) + (e.detail ? measure(e.detail) * 0.875 + 18 : 0) + 30),
    ),
  );

export function CompositionMap({
  api,
  t,
  recipe,
  configs,
  open,
}: {
  api: Api;
  t: Translate;
  recipe: Data;
  configs: Configs;
  open: (ref: Reference) => void;
}) {
  const [focus, setFocus] = useState<string | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  // The drawing is as wide as the map, one unit to a pixel: a wider window holds more cards per row.
  const [W, setW] = useState(1000);
  useEffect(() => {
    const element = svg.current;
    if (!element) return;
    const measure = () => setW(Math.max(LEAST_WIDTH, Math.round(element.getBoundingClientRect().width)));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const map = useMemo(() => compose(recipe, configs), [recipe, configs]);
  const instances = map.shelves.flatMap((s) => s.instances);
  const savedInstances = (configs.Instances ?? []) as Data[];
  // The primary model's own instance heads the upstream band; the shelves below hold the instances the parts reach.
  const upstream = instances.find((n) => n.id === map.body.instance);
  const lowerShelves = map.shelves
    .map((shelf) => ({
      ...shelf,
      instances: shelf.instances.filter((n) => n !== upstream || map.arms.some((a) => a.instance === n.id)),
    }))
    .filter((shelf) => shelf.instances.length);
  const lower = lowerShelves.flatMap((s) => s.instances);
  // Zoom and pan: the view transform applied to the whole drawing, in viewBox units.
  const [view, setView] = useState({ x: 0, y: 0, k: 1 });
  const drag = useRef<{ x: number; y: number; from: typeof view; moved: boolean } | null>(null);
  const calls = useCalls(api);
  // Route instances off the shelves are probed too, so every upstream card shows its health.
  const routeNodes = useMemo(() => {
    const saved = newestInstances(savedInstances);
    const ids = new Set(map.body.alternatives.flatMap((a) => (a.instance ? [a.instance] : [])));
    return [...ids]
      .filter((id) => !instances.some((x) => x.id === id) && saved.has(id))
      .map((id): InstanceNode => {
        const item = saved.get(id)!;
        return {
          id,
          name: id,
          revision: Number(item.Revision),
          driver: String(item.Driver ?? ''),
          endpoint: '',
          group: '',
        };
      });
  }, [map, configs]);
  const probed = [...instances, ...routeNodes];
  const health = useHealth(api, probed);
  const count = (target?: Target) => (target && calls ? (calls.counts.get(targetKey(target)) ?? 0) : 0);
  const callText = (target?: Target) =>
    target && calls
      ? [
          t('mapWindowWeek'),
          t(calls.partial ? 'mapCallsAtLeast' : 'mapCalls', { Count: count(target) }),
          formatted(calls.totals.get(targetKey(target)) ?? new Map(), t('billingGap')),
        ]
          .filter(Boolean)
          .join(' · ')
      : undefined;

  // Instances off the shelves (a switchable route's) show their saved name.
  const nameOf = (id: string) =>
    instances.find((x) => x.id === id)?.name ??
    instanceName(newestInstances(savedInstances).get(id) ?? { Id: id }).label;
  const providerToolText = (name: string) => {
    const key = nativeToolKey(name);
    return key ? t(key) : name;
  };
  // Provider tools show by name, joined; other arms by their alias.
  const armLabel = (arm: Arm) =>
    arm.kind === 'providerTools'
      ? (arm.providerTools ?? []).map((tool) => providerToolText(tool.name)).join('、')
      : arm.label;

  // The upstream band: one card per instance, listing the routes the primary model is called or switched through.
  const upstreamCards = (() => {
    const byInstance = new Map<string, Entry[]>();
    const add = (instance: string | undefined, entry: Entry) => {
      const key = instance ?? '';
      byInstance.set(key, [...(byInstance.get(key) ?? []), entry]);
    };
    if (map.body.instance)
      add(map.body.instance, {
        key: 'own',
        text: map.body.route ?? map.body.binding ?? t('mapPrimary'),
        detail: map.body.model,
        focus: 'body',
        own: true,
      });
    for (const a of map.body.alternatives)
      add(a.instance, {
        key: `route:${a.route}`,
        text: a.route,
        detail: a.model,
        focus: `route:${a.route}`,
        missing: a.missing,
      });
    return [...byInstance].map(([instance, entries]): Card => {
      const title = instance ? nameOf(instance) : t('mapMissing');
      const node = instances.find((x) => x.id === instance);
      const badge = node
        ? driverName(node.driver)
        : instance
          ? instanceName(newestInstances(savedInstances).get(instance) ?? { Id: instance }).badge
          : undefined;
      return {
        key: `up:${instance}`,
        focus: instance ? `instance:${instance}` : '',
        title,
        instance: instance || undefined,
        badge,
        entries,
        w: Math.max(cardWidth(title, undefined, entries), measure(title) + measure(badge ?? '') * 0.9 + 56),
        h: cardHeight(entries.length),
      };
    });
  })();
  // The part band: one card per kind of part, one line per part (per tool group, per provider tool).
  const kindCards = (() => {
    const cards = new Map<ArmKind, { arms: Arm[]; entries: Entry[] }>();
    for (const arm of map.arms) {
      const card = cards.get(arm.kind) ?? { arms: [], entries: [] };
      cards.set(arm.kind, card);
      card.arms.push(arm);
      const base = { focus: arm.key, opens: arm.opens, missing: arm.missing };
      if (arm.kind === 'tools' && arm.tools?.length)
        card.entries.push(
          ...arm.tools.map((g) => ({
            ...base,
            key: `${arm.key}:${g.group}`,
            text: t(groupKeys[g.group]),
            detail: String(g.names.length),
          })),
        );
      else if (arm.kind === 'providerTools' && arm.providerTools?.length)
        card.entries.push(
          ...arm.providerTools.map((tool) => ({
            ...base,
            key: `${arm.key}:${tool.name}`,
            text: providerToolText(tool.name),
            faint: !tool.granted,
          })),
        );
      else card.entries.push({ ...base, key: arm.key, text: armLabel(arm), detail: arm.binding?.model });
    }
    return [...cards].map(([kind, { arms, entries }]) => {
      const title = t(kindKeys[kind]);
      const total =
        kind === 'tools'
          ? arms.reduce((sum, a) => sum + (a.tools ?? []).reduce((s, g) => s + g.names.length, 0), 0)
          : entries.length;
      const shown = total > 1 ? total : undefined;
      return {
        card: {
          key: `kind:${kind}`,
          focus: `kind:${kind}`,
          title,
          count: shown,
          entries,
          w: cardWidth(title, shown, entries),
          h: cardHeight(entries.length),
        } satisfies Card,
        arms,
      };
    });
  })();

  // Bands, top to bottom: upstream cards, the body, part cards, shelves of instances.
  const BODY = { x: W / 2, ...BODY_SIZE };
  const max = W - 40;
  const TOP = 24;
  // Cards whose parts reach an instance stand in the last row, nearest the shelves, so their lines cross no card;
  // when all cards fit one row, those stand in its middle.
  const reaching = (c: (typeof kindCards)[number]) =>
    c.arms.some((a) => a.instance && lower.some((n) => n.id === a.instance));
  const plain = kindCards.filter((c) => !reaching(c));
  const reach = kindCards.filter(reaching);
  const armCards =
    rowsOf(
      [...plain, ...reach].map((c) => c.card),
      max,
    ).length > 1
      ? [...plain, ...reach]
      : [...plain.slice(0, Math.ceil(plain.length / 2)), ...reach, ...plain.slice(Math.ceil(plain.length / 2))];
  const up = place(rowsOf(upstreamCards, max, upstreamCards.length ? 0 : undefined), upstreamCards, BODY.x, TOP, true);
  const bodyTop = upstreamCards.length ? TOP + up.height + 72 : 24;
  const bodyBottom = bodyTop + BODY.height;
  const armTop = bodyBottom + 84;
  const upLanes = lanes(up);
  const parts = place(
    rowsOf(
      armCards.map((c) => c.card),
      max,
    ),
    armCards.map((c) => c.card),
    BODY.x,
    armTop,
  );
  const armBottom = armTop + parts.height;
  const armLanes = lanes(parts);
  // Each shelf is a tray of instance chips under its group's name.
  const chipWidth = (node: InstanceNode) =>
    Math.min(CHIP.most, Math.max(CHIP.min, measure(node.name) + 40, measure(driverName(node.driver)) * 0.875 + 28));
  const trays = lowerShelves.map((shelf) => ({
    w:
      shelf.instances.reduce((sum, n) => sum + chipWidth(n), 0) +
      CHIP.gap * (shelf.instances.length - 1) +
      2 * CHIP.pad,
    h: CHIP.label + CHIP.height + CHIP.pad,
  }));
  const shelfTop = armBottom + 96;
  const shelfBand = place(rowsOf(trays, max), trays, BODY.x, shelfTop);
  const chips = new Map<string, Box>();
  lowerShelves.forEach((shelf, s) => {
    const tray = shelfBand.boxes[s]!;
    let x = tray.x + CHIP.pad;
    for (const node of shelf.instances) {
      const w = chipWidth(node);
      chips.set(node.id, { x, y: tray.y + CHIP.label, w, h: CHIP.height, row: 0 });
      x += w + CHIP.gap;
    }
  });
  const height = lower.length ? shelfTop + shelfBand.height + 24 : armCards.length ? armBottom + 28 : bodyBottom + 40;

  // Where a tentacle leaves the body: spread along its edge in the order of the cards it reaches.
  const rootAt = (x: number, edge: number, reach: number): Point => [
    BODY.x + (reach ? ((x - BODY.x) / reach) * ((BODY.width - 90) / 2) : 0),
    edge,
  ];
  const centreOf = (box: Box) => box.x + box.w / 2;
  const upReach = Math.max(0, ...up.boxes.map((b) => Math.abs(centreOf(b) - BODY.x)));
  const armReach = Math.max(0, ...parts.boxes.map((b) => Math.abs(centreOf(b) - BODY.x)));
  // A part reaching an instance leaves its card's foot and lands on the chip's head, both spread in x order.
  const reaches = armCards.flatMap(({ card, arms }, c) => {
    const box = parts.boxes[c]!;
    const going = arms
      .filter((arm) => arm.instance && chips.has(arm.instance))
      .sort((a, b) => centreOf(chips.get(a.instance!)!) - centreOf(chips.get(b.instance!)!));
    return going.map((arm, k) => ({
      arm,
      card: card.key,
      from: [box.x + (box.w * (k + 1)) / (going.length + 1), box.y + box.h] as Point,
    }));
  });
  const landing = new Map<string, number>();
  for (const id of chips.keys()) {
    const coming = reaches.filter((r) => r.arm.instance === id).sort((a, b) => a.from[0] - b.from[0]);
    coming.forEach((r, j) => landing.set(r.arm.key, (j - (coming.length - 1) / 2) * 10));
  }

  // A focused node lights its whole path: body, tentacle and instance.
  const focusedArm = map.arms.find((a) => a.key === focus);
  const focusedKind = focus?.startsWith('kind:') ? focus.slice('kind:'.length) : undefined;
  const focusedInstance = focus?.startsWith('instance:') ? focus.slice('instance:'.length) : undefined;
  const focusedRoute = map.body.alternatives.find((a) => `route:${a.route}` === focus);
  // Provider tools run at the primary model's instance, so they light together.
  const providerFocus = focusedArm?.kind === 'providerTools';
  const armLit = (arm: Arm) =>
    !focus ||
    focus === arm.key ||
    focusedKind === arm.kind ||
    (!!focusedInstance &&
      (arm.instance === focusedInstance || (arm.kind === 'providerTools' && focusedInstance === map.body.instance)));
  const entryLit = (entry: Entry, card: Card) => {
    if (!focus || focus === entry.focus) return true;
    if (card.instance && focusedInstance === card.instance) return true;
    if (entry.own) return bodyLit;
    if (entry.focus.startsWith('route:')) return focus === 'body';
    const arm = map.arms.find((a) => a.key === entry.focus);
    return !!arm && armLit(arm);
  };
  const upLit = (card: Card) =>
    !focus ||
    (!!card.instance && focusedInstance === card.instance) ||
    card.entries.some((e) => focus === e.focus) ||
    (card.instance === map.body.instance && (focus === 'body' || providerFocus || !!focusedArm || !!focusedKind));
  const bodyLit =
    !focus ||
    focus === 'body' ||
    !!focusedArm ||
    !!focusedKind ||
    !!focusedRoute ||
    focusedInstance === map.body.instance;
  const instanceLit = (id: string) =>
    !focus ||
    focus === `instance:${id}` ||
    map.arms.some((a) => a.instance === id && (focus === a.key || focusedKind === a.kind)) ||
    ((focus === 'body' || providerFocus) && map.body.instance === id);
  const described = map.arms.find((a) => a.key === focus);
  const describedInstance = focusedInstance ? instances.find((x) => x.id === focusedInstance) : undefined;
  const select = (ref?: Reference) => ref && open(ref);
  const press = (ref?: Reference) => (e: KeyboardEvent) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      select(ref);
    }
  };
  const instanceLine = (id?: string) => {
    const node = instances.find((x) => x.id === id);
    return node
      ? `${node.name} · ${driverName(node.driver)}`
      : id === undefined
        ? id
        : instanceText(id, savedInstances);
  };
  const caption = (() => {
    if (focus === 'body')
      return [
        t('mapPrimary'),
        map.body.route && `${t('mapRouteOwn')} ${map.body.route}`,
        map.body.switchable.length ? `${t('mapRouteSwitchable')} ${map.body.switchable.join(', ')}` : undefined,
        map.body.binding,
        map.body.model,
        instanceLine(map.body.instance),
        callText(map.body.target),
        map.body.missing ? t('mapMissing') : undefined,
      ];
    if (described)
      return [
        t(kindKeys[described.kind]),
        described.kind === 'tools' || described.kind === 'providerTools' ? undefined : described.label,
        described.detail,
        described.binding && described.binding.id !== described.detail ? described.binding.id : undefined,
        described.binding?.model,
        instanceLine(described.instance),
        described.kind === 'agent' ? undefined : callText(described.target),
        described.inherited ? t('agentInherit') : undefined,
        described.skills?.length ? t('skill') + ' ' + described.skills.join(', ') : undefined,
        ...(described.tools ?? []).map((g) => `${t(groupKeys[g.group])} ${g.names.join(', ')}`),
        ...(described.providerTools ?? []).map(
          (tool) =>
            `${providerToolText(tool.name)} (${tool.name})${tool.granted ? '' : ` · ${t('mapProviderToolUngranted')}`}`,
        ),
        described.missing ? t('mapMissing') : undefined,
      ];
    if (focusedRoute)
      return [
        t('mapRouteSwitchable'),
        focusedRoute.route,
        focusedRoute.model,
        instanceLine(focusedRoute.instance),
        focusedRoute.missing ? t('mapMissing') : undefined,
      ];
    if (describedInstance)
      return [
        describedInstance.id,
        driverName(describedInstance.driver),
        describedInstance.endpoint,
        describedInstance.group,
        t(healthKeys[health[describedInstance.id] ?? 'untested']),
      ];
    if (focusedInstance) return [instanceLine(focusedInstance)];
    return [];
  })().filter((x): x is string => !!x);

  /** The viewBox units per screen pixel. */
  const unit = () => {
    const box = svg.current?.getBoundingClientRect();
    return box && box.width ? W / box.width : 1;
  };
  /** Zooms by `factor` around a point in viewBox units. */
  const zoom = (factor: number, at: Point = [W / 2, height / 2]) =>
    setView((v) => {
      const k = Math.min(ZOOM.most, Math.max(ZOOM.least, v.k * factor));
      return { k, x: at[0] - ((at[0] - v.x) * k) / v.k, y: at[1] - ((at[1] - v.y) * k) / v.k };
    });
  useEffect(() => {
    const element = svg.current;
    if (!element) return;
    // Ctrl with the wheel zooms around the pointer; the wheel alone scrolls the page.
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const box = element.getBoundingClientRect();
      const scale = W / box.width;
      zoom(Math.exp(-event.deltaY * 0.0015), [(event.clientX - box.left) * scale, (event.clientY - box.top) * scale]);
    };
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  }, [height, W]);
  const grab = (event: PointerEvent<SVGSVGElement>) => {
    if (event.button !== 0) return;
    drag.current = { x: event.clientX, y: event.clientY, from: view, moved: false };
  };
  const move = (event: PointerEvent<SVGSVGElement>) => {
    const d = drag.current;
    if (!d) return;
    const dx = event.clientX - d.x,
      dy = event.clientY - d.y;
    if (!d.moved && Math.hypot(dx, dy) < 4) return;
    if (!d.moved) event.currentTarget.setPointerCapture(event.pointerId);
    d.moved = true;
    const scale = unit();
    setView({ ...d.from, x: d.from.x + dx * scale, y: d.from.y + dy * scale });
  };
  const release = () => {
    // A drag that moved ends without opening the node it started on.
    if (drag.current?.moved) setTimeout(() => (drag.current = null));
    else drag.current = null;
  };
  const hover = (key: string) => ({
    onMouseEnter: () => setFocus(key),
    onFocus: () => setFocus(key),
  });
  /** A card: its head, then one line per entry; a line that opens a configuration is a button. */
  const healthOf = (id: string): Health | undefined =>
    probed.some((x) => x.id === id) ? (health[id] ?? 'untested') : undefined;
  const card = (c: Card, box: Box, lit: boolean, className: string) => {
    const state = c.instance ? healthOf(c.instance) : undefined;
    return (
      <g
        key={c.key}
        className={`map-card ${className}${lit ? '' : ' dim'}`}
        transform={`translate(${box.x} ${box.y})`}
        onMouseLeave={() => setFocus(null)}
        onBlur={() => setFocus(null)}
      >
        <rect className="frame" width={c.w} height={c.h} rx={10} />
        <g className="head" {...(c.focus ? hover(c.focus) : {})}>
          <rect className="hit" width={c.w} height={HEAD} rx={10} />
          {state && <circle className={`map-health ${state}`} cx={14} cy={HEAD / 2 + 1} r={4} />}
          <text className="title" x={state ? 26 : 12} y={HEAD / 2 + 5}>
            {fit(c.title, c.w - (state ? 38 : 24) - (c.count ? 30 : 0) - (c.badge ? measure(c.badge) * 0.9 + 10 : 0))}
          </text>
          {c.badge && (
            <text className="count" x={c.w - 12} y={HEAD / 2 + 5} textAnchor="end">
              {c.badge}
            </text>
          )}
          {c.count !== undefined && (
            <text className="count" x={c.w - 12} y={HEAD / 2 + 5} textAnchor="end">
              {c.count}
            </text>
          )}
          <line x1={10} x2={c.w - 10} y1={HEAD - 0.5} y2={HEAD - 0.5} />
        </g>
        {c.entries.map((e, i) => {
          const detail = e.detail ? fit(e.detail, Math.max(40, c.w * 0.45)) : undefined;
          const room = c.w - 24 - (detail ? measure(detail) * 0.875 + 14 : 0);
          return (
            <g
              key={e.key}
              className={`map-entry${e.opens ? ' opens' : ''}${e.missing ? ' missing' : ''}${e.faint ? ' faint' : ''}${e.own ? ' own' : ''}${entryLit(e, c) ? '' : ' dim'}${focus === e.focus ? ' on' : ''}`}
              transform={`translate(0 ${HEAD + i * LINE})`}
              {...hover(e.focus)}
              {...(e.opens
                ? { role: 'button', tabIndex: 0, onClick: () => select(e.opens), onKeyDown: press(e.opens) }
                : {})}
            >
              <rect className="hit" x={4} y={2} width={c.w - 8} height={LINE - 2} rx={6} />
              <text className="name" x={12} y={LINE / 2 + 5}>
                {fit(e.text, room)}
              </text>
              {detail && (
                <text className="detail" x={c.w - 12} y={LINE / 2 + 5} textAnchor="end">
                  {detail}
                </text>
              )}
            </g>
          );
        })}
      </g>
    );
  };
  return (
    <section className="composition-map" aria-label={t('mapTitle')}>
      <div className="map-zoom" role="group" aria-label={t('mapZoom')}>
        <button type="button" aria-label={t('mapZoomIn')} title={t('mapZoomIn')} onClick={() => zoom(ZOOM.step)}>
          +
        </button>
        <button type="button" aria-label={t('mapZoomOut')} title={t('mapZoomOut')} onClick={() => zoom(1 / ZOOM.step)}>
          −
        </button>
        <button
          type="button"
          disabled={view.k === 1 && view.x === 0 && view.y === 0}
          onClick={() => setView({ x: 0, y: 0, k: 1 })}
        >
          {t('mapZoomReset')}
        </button>
      </div>
      <svg
        ref={svg}
        viewBox={`0 0 ${W} ${height}`}
        role="img"
        aria-label={t('mapTitle')}
        className={drag.current?.moved ? 'dragging' : undefined}
        onMouseLeave={() => setFocus(null)}
        onPointerDown={grab}
        onPointerMove={move}
        onPointerUp={release}
        onPointerCancel={release}
        onClickCapture={(event) => {
          if (drag.current?.moved) {
            event.stopPropagation();
            drag.current = null;
          }
        }}
      >
        <defs>
          <radialGradient id="map-body" cx="50%" cy="30%" r="75%">
            <stop offset="0%" className="map-glow-inner" />
            <stop offset="100%" className="map-glow-outer" />
          </radialGradient>
        </defs>
        <g transform={`translate(${view.x} ${view.y}) scale(${view.k})`}>
          {lowerShelves.map((shelf, s) => {
            const tray = shelfBand.boxes[s]!;
            return (
              <g key={shelf.group} className="map-shelf" transform={`translate(${tray.x} ${tray.y})`}>
                <rect width={tray.w} height={tray.h} rx={12} />
                <text x={CHIP.pad + 2} y={15}>
                  {shelf.group}
                </text>
              </g>
            );
          })}
          {/* Tentacles first, beneath every card. */}
          {upstreamCards.map((c, i) => {
            const box = up.boxes[i]!;
            const end: Point = [centreOf(box), box.y + box.h];
            const primary = !!map.body.instance && c.instance === map.body.instance;
            const width = primary ? armWidth(count(map.body.target)) : 1.6;
            return (
              <path
                key={c.key}
                className={`map-arm ${primary ? 'primary' : 'switch'}${upLit(c) ? '' : ' dim'}${focus && upLit(c) ? ' on' : ''}`}
                d={routed(
                  rootAt(upLanes[i] ?? end[0], bodyTop + 6, upReach),
                  box,
                  up,
                  upLanes[i],
                  width * 1.6,
                  Math.max(1, width * 0.5),
                )}
              />
            );
          })}
          {armCards.map(({ card: c, arms }, i) => {
            const box = parts.boxes[i]!;
            const end: Point = [centreOf(box), box.y];
            const width = armWidth(arms.reduce((sum, a) => sum + (a.kind === 'agent' ? 0 : count(a.target)), 0));
            const lit = arms.some(armLit);
            const on = !!focus && (focusedKind === arms[0]!.kind || arms.some((a) => a.key === focus));
            return (
              <path
                key={c.key}
                className={`map-arm${arms.every((a) => a.missing) ? ' missing' : ''}${lit ? '' : ' dim'}${on ? ' on' : ''}`}
                d={routed(
                  rootAt(armLanes[i] ?? end[0], bodyBottom - 6, armReach),
                  box,
                  parts,
                  armLanes[i],
                  width * 1.6,
                  Math.max(1, width * 0.5),
                )}
              />
            );
          })}
          {reaches.map(({ arm, from }) => {
            const chip = chips.get(arm.instance!)!;
            const to: Point = [centreOf(chip) + (landing.get(arm.key) ?? 0), chip.y];
            const lit = armLit(arm) && (!focus || focus !== 'body');
            return (
              <path
                key={`reach:${arm.key}`}
                className={`map-arm reach${arm.missing ? ' missing' : ''}${lit ? '' : ' dim'}${focus && lit ? ' on' : ''}`}
                d={tentacle(from, to, 1.6, 1, 0)}
              />
            );
          })}
          {upstreamCards.map((c, i) =>
            card(c, up.boxes[i]!, upLit(c), `routes${c.instance === map.body.instance ? ' own' : ''}`),
          )}
          {armCards.map(({ card: c, arms }, i) => card(c, parts.boxes[i]!, arms.some(armLit), 'parts'))}
          <g
            className={`map-body${map.body.missing ? ' missing' : ''}${bodyLit ? '' : ' dim'}`}
            transform={`translate(${BODY.x - BODY.width / 2} ${bodyTop})`}
            onMouseLeave={() => setFocus(null)}
            onBlur={() => setFocus(null)}
            {...hover('body')}
            {...(map.body.binding
              ? {
                  role: 'button',
                  tabIndex: 0,
                  onClick: () => select({ kind: 'Bindings', id: map.body.binding! }),
                  onKeyDown: press({ kind: 'Bindings', id: map.body.binding }),
                }
              : {})}
          >
            <rect width={BODY.width} height={BODY.height} rx={BODY.height / 2} fill="url(#map-body)" />
            <text className="kind" x={BODY.width / 2} y={26} textAnchor="middle">
              {map.body.route ? t('mapPrimaryRoute', { Route: map.body.route }) : t('mapPrimary')}
            </text>
            <text className="model" x={BODY.width / 2} y={50} textAnchor="middle">
              {fit(map.body.model ?? map.body.binding ?? t('mapMissing'), BODY.width - 60)}
            </text>
            <text className="detail" x={BODY.width / 2} y={69} textAnchor="middle">
              {fit(
                [map.body.binding !== map.body.model ? map.body.binding : undefined, instanceLine(map.body.instance)]
                  .filter(Boolean)
                  .join(' · '),
                BODY.width - 60,
              )}
            </text>
          </g>
          {lower.map((node) => {
            const { x, y, w } = chips.get(node.id)!;
            const state = health[node.id] ?? 'untested';
            return (
              <g
                key={node.id}
                className={`map-instance${instanceLit(node.id) ? '' : ' dim'}`}
                transform={`translate(${x} ${y})`}
                onMouseLeave={() => setFocus(null)}
                onBlur={() => setFocus(null)}
                {...hover(`instance:${node.id}`)}
              >
                <rect width={w} height={CHIP.height} rx={8} />
                <circle className={`map-health ${state}`} cx={14} cy={15} r={4} />
                <text className="name" x={26} y={19}>
                  {fit(node.name, w - 34)}
                </text>
                <text className="detail" x={12} y={34}>
                  {fit(driverName(node.driver), w - 20)}
                </text>
              </g>
            );
          })}
        </g>
      </svg>
      <ul className="composition-list">
        {map.body.route && (
          <li>
            <span className="muted">{t('mapRouteOwn')}</span> {map.body.route}
          </li>
        )}
        {map.body.switchable.length > 0 && (
          <li>
            <span className="muted">{t('mapRouteSwitchable')}</span> {map.body.switchable.join(' · ')}
          </li>
        )}
        <li>
          <span className="muted">{t('mapPrimary')}</span> {map.body.model ?? map.body.binding}
          {map.body.instance && <span className="muted"> → {nameOf(map.body.instance)}</span>}
          {callText(map.body.target) && <span className="muted"> · {callText(map.body.target)}</span>}
        </li>
        {map.arms.map((arm) => (
          <li key={arm.key} className={arm.missing ? 'missing' : undefined}>
            <span className="muted">{t(kindKeys[arm.kind])}</span>{' '}
            {arm.kind === 'tools'
              ? arm.tools?.map((g) => `${t(groupKeys[g.group])} ${g.names.length}`).join(' · ')
              : armLabel(arm)}
            {arm.instance && <span className="muted"> → {nameOf(arm.instance)}</span>}
            {arm.kind !== 'agent' && callText(arm.target) && <span className="muted"> · {callText(arm.target)}</span>}
          </li>
        ))}
      </ul>
      <div className="map-caption">
        <p>
          {caption.map((part, i) => (
            <span key={i}>{part}</span>
          ))}
        </p>
      </div>
    </section>
  );
}
const healthKeys = {
  reachable: 'gatewayConnectionOk',
  unreachable: 'gatewayConnectionFailed',
  untested: 'gatewayConnectionUntested',
} as const satisfies Record<Health, string>;
