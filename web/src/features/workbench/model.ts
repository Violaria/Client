// The workbench model of the terminal (cli/src/workbench/model.rs and split.rs, adapted from herdr-app `src/model.rs`
// at commit a547b16 and herdr `src/layout.rs` at commit ee5bfb5, https://github.com/herdrdev, Copyright the herdr
// authors, Apache License 2.0) in TypeScript for the page. Both clients run fixtures/workbench.json and store the
// same layout form. The register in docs/migration/Herdr代码复用.md lists the changes and their tests.
/** The workbench: spaces, each with tabs, each with panes in a split tree, and the view each pane shows. Pure data. */
import type { AttentionItem, AttentionKind, AttentionSubject } from '@armillary/protocol';
import { Failure } from '../../protocol.ts';

/** What a pane shows. Closing a pane closes the view; the work it shows goes on. */
export type View =
  | { kind: 'session'; session: string }
  | { kind: 'run'; session: string; run: string }
  | { kind: 'agentExecution'; session: string; agent: string; execution: string }
  | { kind: 'job'; session: string; job: string }
  | { kind: 'attention' }
  | { kind: 'gatewayUsage' };
/** `horizontal` lays the two halves side by side, `vertical` one above the other. */
export type Direction = 'horizontal' | 'vertical';
export type Node = { pane: number } | { direction: Direction; ratio: number; first: Node; second: Node };

/** The Session a view belongs to. */
export function viewSession(view: View): string | undefined {
  return 'session' in view ? view.session : undefined;
}
export function sameView(left: View, right: View): boolean {
  return JSON.stringify(canonical(left)) === JSON.stringify(canonical(right));
}
function canonical(view: View): unknown[] {
  switch (view.kind) {
    case 'session':
      return [view.kind, view.session];
    case 'run':
      return [view.kind, view.session, view.run];
    case 'agentExecution':
      return [view.kind, view.session, view.agent, view.execution];
    case 'job':
      return [view.kind, view.session, view.job];
    default:
      return [view.kind];
  }
}
/** Whether the view shows an attention item's subject: its own object, or the conversation of its Session. */
export function shows(view: View, subject: AttentionSubject): boolean {
  switch (view.kind) {
    case 'session':
      return subject.sessionId === view.session;
    case 'run':
      return subject.runId === view.run;
    case 'agentExecution':
      return subject.executionId === view.execution;
    case 'job':
      return subject.jobId === view.job;
    default:
      return false;
  }
}
/** The view that shows an item's subject when no pane does: its Run, job or execution, else its Session, else attention. */
export function viewOf(subject: AttentionSubject): View {
  const session = subject.sessionId;
  if (session === undefined) return { kind: 'attention' };
  if (subject.jobId !== undefined) return { kind: 'job', session, job: subject.jobId };
  if (subject.agentId !== undefined && subject.executionId !== undefined)
    return { kind: 'agentExecution', session, agent: subject.agentId, execution: subject.executionId };
  if (subject.runId !== undefined) return { kind: 'run', session, run: subject.runId };
  return { kind: 'session', session };
}
/** herdr's attention priority from Protocol items: what needs the person, then interruptions and failures, then completions. */
export function priority(kind: AttentionKind): number {
  switch (kind) {
    case 'approval':
    case 'decision':
    case 'reconcile':
      return 3;
    case 'interrupted':
    case 'failed':
      return 2;
    case 'completed':
      return 1;
  }
}
export function needsPerson(kind: AttentionKind): boolean {
  return priority(kind) === 3;
}

/** The pane ids of a tree, first half before second. */
export function paneIds(node: Node): number[] {
  return 'pane' in node ? [node.pane] : [...paneIds(node.first), ...paneIds(node.second)];
}
function validRatio(ratio: number): number {
  return Number.isFinite(ratio) ? Math.min(0.9, Math.max(0.1, ratio)) : 0.5;
}
function replacePane(node: Node, target: number, replacement: Node): Node | undefined {
  if ('pane' in node) return node.pane === target ? replacement : undefined;
  const first = replacePane(node.first, target, replacement);
  if (first) return { ...node, first };
  const second = replacePane(node.second, target, replacement);
  return second ? { ...node, second } : undefined;
}
function removePane(node: Node, target: number): Node | undefined {
  if ('pane' in node) return node.pane === target ? undefined : node;
  const first = removePane(node.first, target);
  const second = removePane(node.second, target);
  if (!first) return second;
  if (!second) return first;
  return { ...node, first, second };
}

/** A named piece of work in a space: its split tree and the view in each pane. */
export class Tab {
  root: Node;
  focus: number;
  /** The pane focused before `focus`; closing the focused pane returns there. */
  prevFocus: number | null = null;
  /** The id the next new pane takes; above every id in the tree. */
  next: number;
  views = new Map<number, View>();
  /** Put away (ms since the epoch): out of the tab list, still running. */
  settled: number | null = null;
  id: string;
  name: string;
  constructor(id: string, name: string, view: View) {
    this.id = id;
    this.name = name;
    this.root = { pane: 1 };
    this.focus = 1;
    this.next = 2;
    this.views.set(1, view);
  }
  focusedView(): View | undefined {
    return this.views.get(this.focus);
  }
  /** The Sessions the tab's panes show. */
  sessions(): string[] {
    return [...this.views.values()].flatMap((view) => viewSession(view) ?? []);
  }
  focusPane(id: number): void {
    if (id !== this.focus && paneIds(this.root).includes(id)) {
      this.prevFocus = this.focus;
      this.focus = id;
    }
  }
  /** Splits `target` and shows `view` in the new pane, before or after it; focus stays. Returns the new pane. */
  splitPane(target: number, direction: Direction, view: View, before = false, ratio = 0.5): number | undefined {
    const id = this.next;
    const node: Node = before
      ? { direction, ratio: validRatio(ratio), first: { pane: id }, second: { pane: target } }
      : { direction, ratio: validRatio(ratio), first: { pane: target }, second: { pane: id } };
    const root = replacePane(this.root, target, node);
    if (!root) return undefined;
    this.next++;
    this.root = root;
    this.views.set(id, view);
    return id;
  }
  /** Closes the focused pane, returning focus to the pane it came from while that is open. False for the last pane. */
  closeFocused(): boolean {
    const ids = paneIds(this.root);
    if (ids.length <= 1) return false;
    const target = this.focus;
    const position = ids.indexOf(target);
    const ordered = position + 1 < ids.length ? ids[position + 1]! : ids[position - 1]!;
    const prev = this.prevFocus;
    const focus = prev !== null && prev !== target && ids.includes(prev) ? prev : ordered;
    this.root = removePane(this.root, target)!;
    this.views.delete(target);
    this.focus = focus;
    this.prevFocus = null;
    return true;
  }
  /** Closes any pane; focus stays unless it is the focused one. False for the last pane. */
  closePane(id: number): boolean {
    if (id === this.focus) return this.closeFocused();
    const ids = paneIds(this.root);
    if (ids.length <= 1 || !ids.includes(id)) return false;
    this.root = removePane(this.root, id)!;
    this.views.delete(id);
    if (this.prevFocus === id) this.prevFocus = null;
    return true;
  }
  /** Sets the first half's share of the split at `path` (false: first, true: second), within 0.1 and 0.9. */
  setRatio(path: boolean[], ratio: number): void {
    const set = (node: Node, depth: number): Node => {
      if ('pane' in node) return node;
      if (depth === path.length) return { ...node, ratio: Math.min(0.9, Math.max(0.1, ratio)) };
      return path[depth]
        ? { ...node, second: set(node.second, depth + 1) }
        : { ...node, first: set(node.first, depth + 1) };
    };
    this.root = set(this.root, 0);
  }
}

/** A place to work: its tabs and the selected one. */
export class Space {
  id: string;
  name: string;
  tabs: Tab[];
  active: string | null;
  constructor(id: string, name: string, tabs: Tab[], active: string | null) {
    this.id = id;
    this.name = name;
    this.tabs = tabs;
    this.active = active;
  }
  tab(id: string): Tab | undefined {
    return this.tabs.find((tab) => tab.id === id);
  }
  /** The selected tab, else the first. */
  activeTab(): Tab | undefined {
    return (this.active === null ? undefined : this.tab(this.active)) ?? this.tabs[0];
  }
}

export class Workbench {
  spaces: Space[] = [];
  /** The selected space. */
  active: string | null = null;
  /** The number the next new space or tab id takes. */
  next = 1;
  /** One space with one tab showing `view`. */
  static create(view: View = { kind: 'attention' }): Workbench {
    const workbench = new Workbench();
    workbench.addSpace(view);
    return workbench;
  }
  private freshId(prefix: string): string {
    return `${prefix}${this.next++}`;
  }
  activeSpace(): Space | undefined {
    return (this.active === null ? undefined : this.spaces.find((space) => space.id === this.active)) ?? this.spaces[0];
  }
  activeTab(): Tab | undefined {
    return this.activeSpace()?.activeTab();
  }
  tabs(): Tab[] {
    return this.spaces.flatMap((space) => space.tabs);
  }
  private tab(id: string): Tab | undefined {
    return this.tabs().find((tab) => tab.id === id);
  }
  private spaceOf(tab: string): Space | undefined {
    return this.spaces.find((space) => space.tab(tab) !== undefined);
  }
  /** The view of the focused pane of the selected tab. */
  focusedView(): View | undefined {
    return this.activeTab()?.focusedView();
  }
  /** Adds a space with one tab showing `view` and selects it. */
  addSpace(view: View): string {
    const id = this.freshId('s');
    const tab = this.freshId('t');
    this.spaces.push(new Space(id, String(this.spaces.length + 1), [new Tab(tab, '1', view)], tab));
    this.active = id;
    return id;
  }
  /** Adds a tab showing `view` to the selected space and selects it. */
  addTab(view: View): string | undefined {
    const id = this.freshId('t');
    const space = this.activeSpace();
    if (!space) return undefined;
    space.tabs.push(new Tab(id, String(space.tabs.length + 1), view));
    space.active = id;
    return id;
  }
  /** Shows `view` in the focused pane. */
  show(view: View): void {
    const tab = this.activeTab();
    if (tab) tab.views.set(tab.focus, view);
  }
  /** Focuses a pane showing `view`, the selected tab's first; without one, the focused pane shows it. */
  reveal(view: View): void {
    const active = this.activeTab()?.id;
    let found: [Tab, number] | undefined;
    for (const tab of this.tabs()) {
      const pane = [...tab.views]
        .sort(([left], [right]) => left - right)
        .find(([, shown]) => sameView(shown, view))?.[0];
      if (pane === undefined) continue;
      if (!found || (tab.id === active && found[0].id !== active)) found = [tab, pane];
    }
    if (!found) return this.show(view);
    this.selectTab(found[0].id);
    found[0].focusPane(found[1]);
  }
  /** Splits the focused pane and shows `view` in the new pane, which takes focus. */
  split(direction: Direction, view: View): number | undefined {
    const tab = this.activeTab();
    if (!tab) return undefined;
    const pane = tab.splitPane(tab.focus, direction, view);
    if (pane !== undefined) tab.focusPane(pane);
    return pane;
  }
  /**
   * Closes the focused pane; the last pane closes its tab, the last tab its space, and the last space leaves a fresh
   * one showing attention. Only the view closes: no Session, Run, execution or job is touched.
   */
  closePane(): void {
    const tab = this.activeTab();
    if (!tab || tab.closeFocused()) return;
    this.closeTab(tab.id);
  }
  /** Closes a tab and, with its last tab, its space. */
  closeTab(id: string): void {
    const space = this.spaceOf(id);
    if (!space) return;
    const position = space.tabs.findIndex((tab) => tab.id === id);
    space.tabs.splice(position, 1);
    if (space.active === id) space.active = (space.tabs[position] ?? space.tabs.at(-1))?.id ?? null;
    if (space.tabs.length === 0) this.closeSpace(space.id);
  }
  /** Closes a space. Without spaces left, a fresh one shows attention. */
  closeSpace(id: string): void {
    const index = this.spaces.findIndex((space) => space.id === id);
    if (index < 0) return;
    const wasActive = this.activeSpace()?.id === id;
    this.spaces.splice(index, 1);
    if (this.spaces.length === 0) this.addSpace({ kind: 'attention' });
    else if (wasActive) this.active = (this.spaces[index] ?? this.spaces.at(-1))!.id;
  }
  /** The tabs of the selected space the tab list shows: the ones not put away. */
  listedTabs(): Tab[] {
    return this.activeSpace()?.tabs.filter((tab) => tab.settled === null) ?? [];
  }
  /** Selects the listed tab `offset` places from the selected one. */
  cycleTab(offset: number): void {
    const listed = this.listedTabs().map((tab) => tab.id);
    const current = this.activeTab()?.id;
    if (current === undefined) return;
    const position = listed.indexOf(current);
    if (position < 0) {
      if (listed[0] !== undefined) this.selectTab(listed[0]);
      return;
    }
    const count = listed.length;
    this.selectTab(listed[(((position + offset) % count) + count) % count]!);
  }
  /** Selects the space `offset` places from the selected one. */
  cycleSpace(offset: number): void {
    const current = this.activeSpace();
    if (!current) return;
    const count = this.spaces.length;
    const position = this.spaces.indexOf(current);
    this.active = this.spaces[(((position + offset) % count) + count) % count]!.id;
  }
  /** Selects a tab and its space. Shown again, a settled tab is back. */
  selectTab(id: string): boolean {
    const space = this.spaceOf(id);
    if (!space) return false;
    space.active = id;
    this.active = space.id;
    this.unsettle(id);
    return true;
  }
  /** Puts a tab away. The shown one hands over to the next listed tab of its space, if there is one. */
  settle(id: string, now: number): boolean {
    const tab = this.tab(id);
    if (!tab) return false;
    tab.settled = now;
    const space = this.spaceOf(id)!;
    if (space.activeTab()?.id === id) {
      const position = space.tabs.indexOf(tab);
      const count = space.tabs.length;
      for (let offset = 1; offset < count; offset++) {
        const next = space.tabs[(position + offset) % count]!;
        if (next.settled === null) {
          space.active = next.id;
          break;
        }
      }
    }
    return true;
  }
  unsettle(id: string): boolean {
    const tab = this.tab(id);
    if (!tab || tab.settled === null) return false;
    tab.settled = null;
    return true;
  }
  /** The pane showing an item's subject: its tab and pane. A pane of the object itself beats one of its Session. */
  locate(subject: AttentionSubject): [Tab, number] | undefined {
    let best: [Tab, number, boolean] | undefined;
    for (const tab of this.tabs()) {
      for (const [pane, view] of [...tab.views].sort(([left], [right]) => left - right)) {
        if (!shows(view, subject)) continue;
        const exact = view.kind !== 'session';
        if (!best || (exact && !best[2])) best = [tab, pane, exact];
      }
    }
    return best && [best[0], best[1]];
  }
  /** Jumps to the pane showing an item's subject; without one, a new pane of the selected tab shows it. */
  jump(subject: AttentionSubject): void {
    const found = this.locate(subject);
    if (found) {
      this.selectTab(found[0].id);
      found[0].focusPane(found[1]);
      return;
    }
    this.split('horizontal', viewOf(subject));
  }
  /** The most urgent kind among the items of the Sessions a tab shows. */
  static rollup(tab: Tab, items: readonly AttentionItem[]): AttentionKind | undefined {
    const sessions = tab.sessions();
    let kind: AttentionKind | undefined;
    for (const item of items) {
      if (item.subject.sessionId === undefined || !sessions.includes(item.subject.sessionId)) continue;
      // The last of equally urgent kinds, as the terminal takes it.
      if (kind === undefined || priority(item.kind) >= priority(kind)) kind = item.kind;
    }
    return kind;
  }
  /** Brings back every settled tab that shows a Session with an item that needs the person. Returns whether any came back. */
  recall(items: readonly AttentionItem[]): boolean {
    const urgent = items.filter((item) => needsPerson(item.kind)).flatMap((item) => item.subject.sessionId ?? []);
    let recalled = false;
    for (const tab of this.tabs()) {
      if (tab.settled !== null && tab.sessions().some((session) => urgent.includes(session))) {
        tab.settled = null;
        recalled = true;
      }
    }
    return recalled;
  }
}

const VERSION = 1;
function invalid(reason: string): Failure {
  return new Failure('workbench.layout', `Saved workbench is unusable: ${reason}`);
}
/** The workbench as saved, in the form the terminal writes. */
export function encode(workbench: Workbench): unknown {
  return {
    version: VERSION,
    spaces: workbench.spaces.map((space) => ({
      id: space.id,
      name: space.name,
      active: space.active,
      tabs: space.tabs.map((tab) => ({
        id: tab.id,
        name: tab.name,
        settled: tab.settled,
        focus: tab.focus,
        root: tab.root,
        views: Object.fromEntries([...tab.views].sort(([left], [right]) => left - right)),
      })),
    })),
    active: workbench.active,
    next: workbench.next,
  };
}
const viewKeys: Record<View['kind'], string[]> = {
  session: ['session'],
  run: ['session', 'run'],
  agentExecution: ['session', 'agent', 'execution'],
  job: ['session', 'job'],
  attention: [],
  gatewayUsage: [],
};
function record(value: unknown, what: string): Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) throw invalid(`${what} is not an object`);
  return value as Record<string, unknown>;
}
function text(value: unknown, what: string): string {
  if (typeof value !== 'string') throw invalid(`${what} is not text`);
  return value;
}
function count(value: unknown, what: string): number {
  if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) throw invalid(`${what} is not a count`);
  return value;
}
function loadView(value: unknown): View {
  const view = record(value, 'a view');
  const keys = viewKeys[view.kind as View['kind']];
  if (!keys) throw invalid('a view has an unknown kind');
  if (Object.keys(view).length !== keys.length + 1) throw invalid('a view has unknown fields');
  for (const key of keys) text(view[key], `a view's ${key}`);
  return view as unknown as View;
}
function loadNode(value: unknown, panes: number[]): Node {
  const node = record(value, 'a split node');
  if ('pane' in node) {
    const pane = count(node.pane, 'a pane');
    if (panes.includes(pane)) throw invalid('a pane appears twice');
    panes.push(pane);
    return { pane };
  }
  if (node.direction !== 'horizontal' && node.direction !== 'vertical') throw invalid('a split has no direction');
  const ratio = node.ratio;
  if (typeof ratio !== 'number' || !(ratio > 0 && ratio < 1)) throw invalid('a split ratio lies outside (0, 1)');
  return { direction: node.direction, ratio, first: loadNode(node.first, panes), second: loadNode(node.second, panes) };
}
/** A saved workbench, checked whole: every pane has a view, focus and selections name what exists. */
export function decode(value: unknown): Workbench {
  const saved = record(value, 'the layout');
  if (saved.version !== VERSION) throw invalid('unknown version');
  if (!Array.isArray(saved.spaces) || saved.spaces.length === 0) throw invalid('no space');
  const workbench = new Workbench();
  for (const savedSpace of saved.spaces) {
    const space = record(savedSpace, 'a space');
    if (!Array.isArray(space.tabs) || space.tabs.length === 0) throw invalid('a space has no tab');
    const tabs = space.tabs.map((savedTab) => {
      const entry = record(savedTab, 'a tab');
      const panes: number[] = [];
      const root = loadNode(entry.root, panes);
      const views = Object.entries(record(entry.views, 'the views'));
      const focus = count(entry.focus, 'the focus');
      const viewed = views.map(([pane]) => Number(pane)).sort((left, right) => left - right);
      const ordered = [...panes].sort((left, right) => left - right);
      if (JSON.stringify(viewed) !== JSON.stringify(ordered) || !panes.includes(focus))
        throw invalid('panes, views and focus disagree');
      const tab = new Tab(text(entry.id, 'a tab id'), text(entry.name, 'a tab name'), { kind: 'attention' });
      tab.root = root;
      tab.focus = focus;
      tab.next = Math.max(...panes) + 1;
      tab.views = new Map(views.map(([pane, view]) => [Number(pane), loadView(view)]));
      tab.settled = entry.settled === null ? null : count(entry.settled, 'a settled time');
      return tab;
    });
    const active = space.active === null ? null : text(space.active, 'a selected tab');
    if (active !== null && !tabs.some((tab) => tab.id === active)) throw invalid('a space selects a missing tab');
    workbench.spaces.push(new Space(text(space.id, 'a space id'), text(space.name, 'a space name'), tabs, active));
  }
  const active = saved.active === null ? null : text(saved.active, 'the selected space');
  if (active !== null && !workbench.spaces.some((space) => space.id === active))
    throw invalid('the selected space is missing');
  workbench.active = active;
  workbench.next = count(saved.next, 'the next id');
  return workbench;
}
