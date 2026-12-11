import { instanceName, instanceText, newestInstances } from './instanceName.ts';
import { nativeToolKey } from '../conversation/nativeTools.ts';
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type { GatewayHealthView, GatewayUsagePage } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { send } from '../gateway/client.ts';
import type { Data } from './editor.ts';
import {
  armWidth,
  compose,
  countCalls,
  targetKey,
  type Arm,
  type ArmKind,
  type Calls,
  type Configs,
  type InstanceNode,
  type Reference,
  type Target,
  type ToolGroup,
} from './composition.ts';

const WINDOWS = { day: 86_400_000, week: 7 * 86_400_000, month: 30 * 86_400_000 } as const;
type Span = keyof typeof WINDOWS;
/** Usage pages read per window: 25 pages of 200 attempts. */
const PAGES = 25;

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
const windowKeys = { day: 'mapWindowDay', week: 'mapWindowWeek', month: 'mapWindowMonth' } as const;

type Health = 'reachable' | 'unreachable' | 'untested';

/** Gateway calls per target in the window, and whether the read stopped at its limit. */
function useCalls(api: Api, span: Span) {
  const [calls, setCalls] = useState<{ counts: Calls; partial: boolean } | null>(null);
  useEffect(() => {
    if (!supports(api, 'ModelGatewayManagement')) return;
    let live = true;
    void (async () => {
      const until = Date.now(),
        counts: Calls = new Map(),
        seen = new Set<string>();
      let after: number | undefined,
        partial = false;
      for (let page = 0; ; page++) {
        if (page === PAGES) {
          partial = true;
          break;
        }
        const result = await send<GatewayUsagePage>(api, {
          operation: 'Usage/Query',
          input: {
            FromUnixMs: until - WINDOWS[span],
            UntilUnixMs: until,
            Limit: 200,
            ...(after ? { AfterSequence: after } : {}),
          },
        });
        countCalls(result.Items, counts, seen);
        if (!result.NextSequence) break;
        after = result.NextSequence;
      }
      if (live) setCalls({ counts, partial });
    })().catch(() => live && setCalls(null));
    return () => {
      live = false;
    };
  }, [api, span]);
  return calls;
}

/** The last probe result of each shown instance, read without probing. */
function useHealth(api: Api, instances: InstanceNode[]) {
  const [health, setHealth] = useState<Record<string, Health>>({});
  const key = instances.map((n) => `${n.id}:${n.revision}`).join(',');
  useEffect(() => {
    if (!supports(api, 'ModelGatewayManagement')) return;
    let live = true;
    void Promise.all(
      instances
        .filter((n) => n.revision > 0)
        .map((n) =>
          send<GatewayHealthView>(api, {
            operation: 'Health/Read',
            input: { Instance: { Id: n.id, Revision: n.revision } },
          })
            .then((view): [string, Health] => [
              n.id,
              view.LastProbeOk === undefined ? 'untested' : view.LastProbeOk ? 'reachable' : 'unreachable',
            ])
            .catch((): [string, Health] => [n.id, 'untested']),
        ),
    ).then((pairs) => live && setHealth(Object.fromEntries(pairs)));
    return () => {
      live = false;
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
/** Shortens text to about `width` pixels at the map's 12 px type. */
function fit(text: string, width: number): string {
  let used = 0;
  for (let i = 0; i < text.length; i++) {
    used += text.charCodeAt(i) > 0x2e80 ? 12 : 6.6;
    if (used > width) return `${text.slice(0, Math.max(1, i - 1))}…`;
  }
  return text;
}

const W = 1000;
const BODY = { x: W / 2, width: 320, height: 84 };
/** How far the map may be zoomed out and in. */
const ZOOM = { least: 0.4, most: 4, step: 1.25 };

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
  const [span, setSpan] = useState<Span>('week'),
    [focus, setFocus] = useState<string | null>(null);
  const map = useMemo(() => compose(recipe, configs), [recipe, configs]);
  const instances = map.shelves.flatMap((s) => s.instances);
  const savedInstances = (configs.Instances ?? []) as Data[];
  // The primary model's own instance stands above it; the shelves below hold the instances the other parts reach.
  const upstream = instances.find((n) => n.id === map.body.instance);
  const lowerShelves = map.shelves
    .map((shelf) => ({
      ...shelf,
      instances: shelf.instances.filter((n) => n !== upstream || map.arms.some((a) => a.instance === n.id)),
    }))
    .filter((shelf) => shelf.instances.length);
  const lower = lowerShelves.flatMap((s) => s.instances);
  // Zoom and pan: the view transform applied to the whole drawing, in viewBox units.
  const svg = useRef<SVGSVGElement>(null);
  const [view, setView] = useState({ x: 0, y: 0, k: 1 });
  const drag = useRef<{ x: number; y: number; from: typeof view; moved: boolean } | null>(null);
  const calls = useCalls(api, span);
  const health = useHealth(api, instances);
  const count = (target?: Target) => (target && calls ? (calls.counts.get(targetKey(target)) ?? 0) : 0);
  const callText = (target?: Target) =>
    target && calls ? t(calls.partial ? 'mapCallsAtLeast' : 'mapCalls', { Count: count(target) }) : undefined;

  // Positions: arms on one row, or two staggered rows when crowded.
  const n = map.arms.length;
  const column = (i: number) => i;
  const single = (W - 40) / (n + 1) >= 72;
  const armBox = Math.min(140, ((W - 40) / (n + 1)) * (single ? 1 : 2) - 8);
  const margin = armBox / 2 + 12;
  const spacing = n > 1 ? (W - 2 * margin) / (n - 1) : 0;
  const armAt = (i: number): Point => [
    n > 1 ? margin + spacing * column(i) : BODY.x,
    ARM_Y + (single ? 0 : column(i) % 2 ? 30 : -30),
  ];
  const gap = 28;
  const gaps = gap * (lowerShelves.length - 1);
  const flatSlot = (W - 40 - gaps) / Math.max(lower.length, 1);
  // A crowded row alternates its chips above and below the shelf line, so each chip spans two slots;
  // the slot then leaves room for the half chip that reaches past each end of the row.
  const tiered = flatSlot < 130;
  const chipSlot = tiered ? (W - 40 - gaps + 26) / (lower.length + 1) : flatSlot;
  const chip = Math.min(170, tiered ? chipSlot * 2 - 26 : chipSlot - 10);
  const overhang = Math.max(0, (chip - chipSlot) / 2);
  const tier = tiered ? 24 : 0;
  // Top to bottom: the primary model's instance, the primary model, what the Recipe uses, the instances it reaches.
  const TOP_Y = 40;
  const TOP_CHIP = 180;
  // The upstream row: the primary model's instance in the middle, the routes a Session may switch to beside it.
  const upstreamRow = [...(upstream ? ['Upstream'] : []), ...map.body.alternatives.map((a) => `route:${a.route}`)];
  const middle = Math.floor((upstreamRow.length - 1) / 2);
  const topOrder = upstreamRow.map((_, i) => (i === 0 ? middle : i <= middle ? i - 1 : i));
  const topStep = Math.min(TOP_CHIP + 20, (W - 40) / Math.max(upstreamRow.length, 1));
  const topChip = Math.min(TOP_CHIP, topStep - 16);
  const topAt = (i: number): Point => [
    BODY.x + (topOrder[i]! - (upstreamRow.length - 1) / 2) * topStep + (upstreamRow.length === 1 ? 70 : 0),
    TOP_Y,
  ];
  const bodyTop = upstreamRow.length ? TOP_Y + 21 + 90 : 20;
  const bodyBottom = bodyTop + BODY.height;
  const ARM_Y = bodyBottom + 146;
  const SHELF_Y = ARM_Y + 180;
  const used = chipSlot * lower.length + gaps;
  const placed = new Map<string, Point>();
  const left = Math.min(Math.max(20 + overhang, BODY.x - used / 2), W - 20 - overhang - used);
  const shelves = lowerShelves.map((shelf, s) => {
    const before = lowerShelves.slice(0, s).reduce((sum, x) => sum + x.instances.length, 0);
    const start = left + before * chipSlot + s * gap;
    shelf.instances.forEach((node, i) =>
      placed.set(node.id, [start + chipSlot * (i + 0.5), SHELF_Y + ((before + i) % 2 ? tier : -tier)]),
    );
    return { shelf, start, end: start + chipSlot * shelf.instances.length };
  });
  const spread = Math.min(BODY.width - 70, (n + 1) * 24);
  const rootAt = (i: number): Point => [
    n > 1 ? BODY.x - spread / 2 + (spread * column(i)) / (n - 1) : BODY.x,
    bodyBottom - 6,
  ];

  // A focused node lights its whole path: body, tentacle and instance.
  const focusedArm = map.arms.find((a) => a.key === focus);
  const focusedInstance = focus?.startsWith('instance:') ? focus.slice('instance:'.length) : undefined;
  // Provider tools run at the primary model's instance, so they light together.
  const providerFocus = focusedArm?.kind === 'providerTools';
  const lit = (key: string) => {
    if (!focus || focus === key) return true;
    if (key === 'providerTools') return focusedInstance === map.body.instance;
    if (key.startsWith('route:')) return focus === 'body';
    if (key === 'body' && focus.startsWith('route:')) return true;
    if (key === 'body') return !!focusedArm || focusedInstance === map.body.instance;
    if (key === 'stalk') return focus === 'body' || providerFocus || focusedInstance === map.body.instance;
    if (key.startsWith('instance:')) {
      const id = key.slice('instance:'.length);
      return focusedArm?.instance === id || ((focus === 'body' || providerFocus) && map.body.instance === id);
    }
    return !!focusedInstance && map.arms.find((a) => a.key === key)?.instance === focusedInstance;
  };
  const described = focus === 'body' ? undefined : map.arms.find((a) => a.key === focus);
  const describedInstance = focus?.startsWith('instance:')
    ? instances.find((x) => `instance:${x.id}` === focus)
    : undefined;
  const select = (ref?: Reference) => ref && open(ref);
  const press = (ref?: Reference) => (e: KeyboardEvent) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      select(ref);
    }
  };
  // A binding's own driver replaces its instance's driver in the line.
  const instanceLine = (id?: string, driver?: string) => {
    const node = instances.find((x) => x.id === id);
    return node ? `${node.name} · ${driver ?? node.driver}` : id === undefined ? id : instanceText(id, savedInstances);
  };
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
  const caption = (() => {
    if (focus === 'body')
      return [
        t('mapPrimary'),
        map.body.route && `${t('mapRouteOwn')} ${map.body.route}`,
        map.body.switchable.length ? `${t('mapRouteSwitchable')} ${map.body.switchable.join(', ')}` : undefined,
        map.body.binding,
        map.body.model,
        instanceLine(map.body.instance, map.body.driver),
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
        instanceLine(described.instance, described.driver),
        described.kind === 'agent' ? undefined : callText(described.target),
        ...(described.tools ?? []).map((g) => `${t(groupKeys[g.group])} ${g.names.join(', ')}`),
        ...(described.providerTools ?? []).map(
          (tool) =>
            `${providerToolText(tool.name)} (${tool.name})${tool.granted ? '' : ` · ${t('mapProviderToolUngranted')}`}`,
        ),
        described.missing ? t('mapMissing') : undefined,
      ];
    if (focus?.startsWith('route:')) {
      const alternative = map.body.alternatives.find((a) => `route:${a.route}` === focus);
      if (alternative)
        return [
          t('mapRouteSwitchable'),
          alternative.route,
          alternative.model,
          instanceLine(alternative.instance),
          alternative.missing ? t('mapMissing') : undefined,
        ];
    }
    if (describedInstance)
      return [
        describedInstance.id,
        describedInstance.driver,
        describedInstance.endpoint,
        describedInstance.group,
        t(healthKeys[health[describedInstance.id] ?? 'untested']),
      ];
    return [];
  })().filter((x): x is string => !!x);

  const height = lower.length ? SHELF_Y + 70 + tier : n ? ARM_Y + (single ? 0 : 30) + 40 : bodyBottom + 70;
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
    // The wheel zooms around the pointer; the page does not scroll under the map.
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      const box = element.getBoundingClientRect();
      const scale = W / box.width;
      zoom(Math.exp(-event.deltaY * 0.0015), [(event.clientX - box.left) * scale, (event.clientY - box.top) * scale]);
    };
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  }, [height]);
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
            <stop offset="0%" stopColor="#2a2a3c" />
            <stop offset="100%" stopColor="#141c38" />
          </radialGradient>
        </defs>
        <g transform={`translate(${view.x} ${view.y}) scale(${view.k})`}>
          {shelves.map(({ shelf, start }, s) => (
            <g key={shelf.group} className="map-shelf">
              <text x={start - (s === 0 ? overhang : 0) + 4} y={SHELF_Y - 34 - tier}>
                {shelf.group}
              </text>
            </g>
          ))}
          {map.body.alternatives.map((alternative, i) => {
            const at = topAt(i + (upstream ? 1 : 0));
            const key = `route:${alternative.route}`;
            return (
              <g
                key={key}
                className={`map-route${alternative.missing ? ' missing' : ''}${lit(key) ? '' : ' dim'}`}
                onMouseEnter={() => setFocus(key)}
                onFocus={() => setFocus(key)}
                onMouseLeave={() => setFocus(null)}
                onBlur={() => setFocus(null)}
              >
                <path
                  className="map-arm switch"
                  d={tentacle(
                    [BODY.x + (at[0] - BODY.x) * 0.3, bodyTop + 8],
                    [at[0], at[1] + 21],
                    2.4,
                    1,
                    (at[0] < BODY.x ? -1 : 1) * 8,
                  )}
                />
                <g transform={`translate(${at[0] - topChip / 2} ${at[1] - 20})`}>
                  <rect width={topChip} height={42} rx={8} />
                  <text className="name" x={12} y={19}>
                    {fit(alternative.route, topChip - 24)}
                  </text>
                  <text className="detail" x={12} y={34}>
                    {fit(
                      [alternative.model, alternative.instance && nameOf(alternative.instance)]
                        .filter(Boolean)
                        .join(' · ') || t('mapMissing'),
                      topChip - 24,
                    )}
                  </text>
                </g>
              </g>
            );
          })}
          {upstream && (
            <path
              className={`map-arm primary${lit('stalk') ? '' : ' dim'}`}
              d={tentacle(
                [BODY.x, bodyTop + 6],
                [topAt(0)[0], TOP_Y + 21],
                armWidth(count(map.body.target)) * 1.6,
                Math.max(1, armWidth(count(map.body.target)) * 0.5),
                -12,
              )}
            />
          )}
          {map.arms.map((arm, i) => {
            const at = armAt(i);
            const width = arm.kind === 'agent' ? 1.5 : armWidth(count(arm.target));
            const end = arm.instance ? placed.get(arm.instance) : undefined;
            const bow = (at[0] < BODY.x ? -1 : 1) * Math.min(18, Math.abs(at[0] - BODY.x) / 14);
            const tone = arm.missing ? ' missing' : '';
            return (
              <g
                key={arm.key}
                className={`map-limb${lit(arm.key) ? '' : ' dim'}`}
                onMouseEnter={() => setFocus(arm.key)}
                onFocus={() => setFocus(arm.key)}
                onMouseLeave={() => setFocus(null)}
                onBlur={() => setFocus(null)}
              >
                <path
                  className={`map-arm${tone}`}
                  d={tentacle(rootAt(i), [at[0], at[1] - 20], width * 1.6, Math.max(1, width * 0.5), bow)}
                />
                {end && (
                  <path
                    className={`map-arm reach${tone}`}
                    d={tentacle([at[0], at[1] + 20], [end[0], end[1] - 20], Math.max(1, width * 0.5), 1, 0)}
                  />
                )}
                <g
                  className={`map-node${arm.opens ? ' opens' : ''}${tone}`}
                  transform={`translate(${at[0] - armBox / 2} ${at[1] - 20})`}
                  {...(arm.opens
                    ? { role: 'button', tabIndex: 0, onClick: () => select(arm.opens), onKeyDown: press(arm.opens) }
                    : {})}
                >
                  <rect width={armBox} height={40} rx={10} />
                  <text className="kind" x={8} y={15}>
                    {fit(t(kindKeys[arm.kind]), armBox - 16)}
                  </text>
                  <text className="name" x={8} y={31}>
                    {fit(armLabel(arm), armBox - 16)}
                  </text>
                </g>
              </g>
            );
          })}
          <g
            className={`map-body${map.body.missing ? ' missing' : ''}${lit('body') ? '' : ' dim'}`}
            transform={`translate(${BODY.x - BODY.width / 2} ${bodyTop})`}
            onMouseEnter={() => setFocus('body')}
            onFocus={() => setFocus('body')}
            onMouseLeave={() => setFocus(null)}
            onBlur={() => setFocus(null)}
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
          {[
            ...lower.map((node) => ({ node, at: placed.get(node.id)!, width: chip, key: node.id })),
            ...(upstream ? [{ node: upstream, at: topAt(0), width: topChip, key: 'Upstream' }] : []),
          ].map(({ node, at: [x, y], width: chip, key }) => {
            const state = health[node.id] ?? 'untested';
            return (
              <g
                key={key}
                className={`map-instance${lit(`instance:${node.id}`) ? '' : ' dim'}`}
                transform={`translate(${x - chip / 2} ${y - 20})`}
                onMouseEnter={() => setFocus(`instance:${node.id}`)}
                onFocus={() => setFocus(`instance:${node.id}`)}
                onMouseLeave={() => setFocus(null)}
                onBlur={() => setFocus(null)}
              >
                <rect width={chip} height={42} rx={8} />
                <circle className={`map-health ${state}`} cx={14} cy={15} r={4} />
                <text className="name" x={26} y={19}>
                  {fit(node.name, chip - 34)}
                </text>
                <text className="detail" x={12} y={34}>
                  {fit(node.driver, chip - 20)}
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
        <div className="actions config-mode" role="group" aria-label={t('mapWindow')}>
          {(Object.keys(WINDOWS) as Span[]).map((w) => (
            <button key={w} type="button" aria-pressed={span === w} onClick={() => setSpan(w)}>
              {t(windowKeys[w])}
            </button>
          ))}
        </div>
      </div>
    </section>
  );
}
const healthKeys = {
  reachable: 'gatewayConnectionOk',
  unreachable: 'gatewayConnectionFailed',
  untested: 'gatewayConnectionUntested',
} as const satisfies Record<Health, string>;
