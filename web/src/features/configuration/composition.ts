import { instanceName } from './instanceName.ts';
import { RETRIEVAL } from './knowledge.ts';
/**
 * What one Agent Recipe is made of: its primary model, the things it can use, and the backend instances behind them.
 * Computed from the draft and the latest published configurations it names, so the map follows each edit.
 */
import { object, type Data } from './editor.ts';
import { declaredToolName } from '../conversation/nativeTools.ts';

/** A gateway target whose calls the usage ledger counts. */
export interface Target {
  kind: 'model' | 'capability';
  id: string;
}
export type ArmKind =
  | 'model'
  | 'capability'
  | 'knowledge'
  | 'sourceMemory'
  | 'memory'
  | 'agent'
  | 'workflow'
  | 'skill'
  | 'search'
  | 'tools'
  | 'providerTools';
/** The configuration a node opens. */
export interface Reference {
  kind: string;
  id: string;
}
export interface Arm {
  key: string;
  kind: ArmKind;
  /** The alias the Recipe gives it, or the configuration name. */
  label: string;
  /** What it is: a capability ID, a provider model, a workflow name. */
  detail?: string;
  opens?: Reference;
  /** The binding the arm calls through the gateway, with its configuration. */
  binding?: Reference & { model?: string };
  /** The driver the binding names when it is not its instance's driver. */
  driver?: string;
  target?: Target;
  /** The backend instance serving the binding. */
  instance?: string;
  /** A named configuration with no published version. */
  missing?: boolean;
  /** Tools by group, for the tools arm. */
  tools?: { group: ToolGroup; names: string[] }[];
  /** The provider tools of the primary model, with whether the Recipe grants each. */
  providerTools?: { name: string; granted: boolean }[];
}
export interface InstanceNode {
  id: string;
  /** The name the console shows: the display name, else the label after `@`. */
  name: string;
  revision: number;
  driver: string;
  endpoint: string;
  group: string;
}
export interface Shelf {
  group: string;
  instances: InstanceNode[];
}
export interface Body {
  binding?: string;
  model?: string;
  instance?: string;
  /** The driver the primary binding names when it is not its instance's driver. */
  driver?: string;
  target?: Target;
  missing: boolean;
  /** The route the recipe calls its primary model through. */
  route?: string;
  /** Other routes a Session may switch the primary model to. */
  switchable: string[];
  /** Those routes with the model each serves first and its instance. */
  alternatives: Alternative[];
}
export interface Alternative {
  route: string;
  model?: string;
  instance?: string;
  missing: boolean;
}
export interface Composition {
  body: Body;
  arms: Arm[];
  /** How many arms lie left of the body's own tentacle. */
  split: number;
  shelves: Shelf[];
}

export type Configs = Partial<Record<string, readonly unknown[]>>;

/** The published version a reference names, else the latest version of that ID. */
export function resolve(configs: Configs, kind: string, ref: unknown): Data | undefined {
  const id = object(ref) ? ref.id : typeof ref === 'string' ? ref : undefined;
  if (typeof id !== 'string') return undefined;
  const versions = (configs[kind] ?? []).filter((item): item is Data => object(item) && item.id === id);
  if (!versions.length) return undefined;
  const revision = object(ref) ? ref.revision : undefined;
  return (
    versions.find((item) => item.revision === revision) ??
    versions.reduce((top, item) => (Number(item.revision) > Number(top.revision) ? item : top))
  );
}
const idOf = (ref: unknown): string | undefined =>
  object(ref) && typeof ref.id === 'string' ? ref.id : typeof ref === 'string' ? ref : undefined;
const entries = (value: unknown): [string, unknown][] => (object(value) ? Object.entries(value) : []);

export const TOOL_GROUPS = [
  'files',
  'execution',
  'capabilities',
  'memory',
  'agents',
  'schedule',
  'web',
  'other',
] as const;
export type ToolGroup = (typeof TOOL_GROUPS)[number];
export function toolGroup(name: string): ToolGroup {
  if (['Read', 'InspectFile', 'Write', 'Edit', 'Glob', 'Grep'].includes(name)) return 'files';
  if (name === 'Exec' || /Job$/.test(name)) return 'execution';
  if (name === 'CallCapability') return 'capabilities';
  if (name.startsWith('Memory')) return 'memory';
  if (name.startsWith('Agent')) return 'agents';
  if (name.startsWith('Cron')) return 'schedule';
  if (name.startsWith('Web')) return 'web';
  return 'other';
}

/** A model binding's instance and model, as an arm continues to them. */
function modelBinding(configs: Configs, ref: unknown) {
  const binding = resolve(configs, 'bindings', ref);
  const id = idOf(ref);
  return {
    missing: !binding,
    ...(id
      ? {
          binding: { kind: 'bindings', id, ...modelName(binding?.providerModel) },
          target: { kind: 'model', id } as Target,
        }
      : {}),
    ...instanceOf(binding),
  };
}
function capabilityBinding(configs: Configs, ref: unknown) {
  const binding = resolve(configs, 'capabilityBindings', ref);
  const id = idOf(ref);
  return {
    missing: !binding,
    ...(id
      ? {
          binding: { kind: 'capabilityBindings', id, ...modelName(binding?.model) },
          target: { kind: 'capability', id } as Target,
        }
      : {}),
    ...(binding && idOf(binding.capability) ? { detail: idOf(binding.capability)! } : {}),
    ...instanceOf(binding),
  };
}
const modelName = (model: unknown) => (typeof model === 'string' ? { model } : {});
const instanceOf = (binding: Data | undefined) => {
  const id = idOf(binding?.instance);
  return {
    ...(id ? { instance: id } : {}),
    ...(typeof binding?.driver === 'string' ? { driver: binding.driver } : {}),
  };
};

/** The model a route serves first: the lowest priority value, then the candidate ID. */
function firstModel(route: Data | undefined): unknown {
  const models = (Array.isArray(route?.candidates) ? route.candidates : [])
    .filter((c): c is Data => object(c) && object(c.target) && c.target.kind === 'model')
    .sort((a, b) => Number(a.priority) - Number(b.priority) || String(a.id).localeCompare(String(b.id)));
  return object(models[0]?.target) ? models[0].target.reference : undefined;
}

export function compose(recipe: Data, configs: Configs): Composition {
  const own = idOf(recipe.modelRoute);
  const main = modelBinding(
    configs,
    own ? firstModel(resolve(configs, 'routes', recipe.modelRoute)) : recipe.modelBinding,
  );
  const selected =
    object(recipe.modelSelection) && Array.isArray(recipe.modelSelection.routes) ? recipe.modelSelection.routes : [];
  const body: Body = {
    missing: main.missing,
    ...(own ? { route: own } : {}),
    switchable: [...new Set(selected.filter((r): r is string => typeof r === 'string' && r !== own))],
    alternatives: [],
    ...(main.binding ? { binding: main.binding.id, target: main.target } : {}),
    ...(main.binding?.model ? { model: main.binding.model } : {}),
    ...(main.instance ? { instance: main.instance } : {}),
    ...(main.driver ? { driver: main.driver } : {}),
  };
  body.alternatives = body.switchable.map((route) => {
    const b = modelBinding(configs, firstModel(resolve(configs, 'routes', route)));
    return {
      route,
      missing: b.missing,
      ...(b.binding?.model ? { model: b.binding.model } : {}),
      ...(b.instance ? { instance: b.instance } : {}),
    };
  });
  const arms: Arm[] = [];
  for (const [alias, ref] of entries(recipe.modelBindings)) {
    const b = modelBinding(configs, ref);
    arms.push({ key: `model:${alias}`, kind: 'model', label: alias, ...b, ...(b.binding ? { opens: b.binding } : {}) });
  }
  for (const [alias, ref] of entries(recipe.capabilityBindings)) {
    const b = capabilityBinding(configs, ref);
    arms.push({
      key: `capability:${alias}`,
      kind: b.detail === RETRIEVAL ? 'knowledge' : 'capability',
      label: alias,
      ...b,
      ...(b.binding ? { opens: b.binding } : {}),
    });
  }
  const memory = object(recipe.sourceMemory) ? recipe.sourceMemory.bindings : undefined;
  for (const [name, binding] of entries(memory)) {
    if (!object(binding)) continue;
    const archive = idOf(binding.archive);
    const plan = object(binding.recall) && object(binding.recall.plan) ? binding.recall.plan : undefined;
    const rerank = plan?.rerank ? capabilityBinding(configs, plan.rerank) : undefined;
    arms.push({
      key: `sourceMemory:${name}`,
      kind: 'sourceMemory',
      label: name,
      ...(archive ? { detail: archive, opens: { kind: 'memoryArchives', id: archive } } : {}),
      missing: !resolve(configs, 'memoryArchives', binding.archive) || !!rerank?.missing,
      ...(rerank?.binding ? { binding: rerank.binding, target: rerank.target! } : {}),
      ...(rerank?.instance ? { instance: rerank.instance } : {}),
      ...(rerank?.driver ? { driver: rerank.driver } : {}),
    });
  }
  const spaces = object(recipe.memory) ? recipe.memory.bindings : undefined;
  for (const [name, binding] of entries(spaces)) {
    const space = object(binding) ? idOf(binding.space) : undefined;
    arms.push({
      key: `memory:${name}`,
      kind: 'memory',
      label: name,
      missing: !object(binding) || !resolve(configs, 'memorySpaces', binding.space),
      ...(space ? { detail: space, opens: { kind: 'memorySpaces', id: space } } : {}),
    });
  }
  const roles = object(recipe.agents) ? recipe.agents.bindings : undefined;
  for (const [alias, ref] of entries(roles)) {
    const role = resolve(configs, 'agents', ref);
    const id = idOf(ref);
    const b = role
      ? modelBinding(
          configs,
          role.modelRoute ? firstModel(resolve(configs, 'routes', role.modelRoute)) : role.modelBinding,
        )
      : undefined;
    arms.push({
      key: `agent:${alias}`,
      kind: 'agent',
      label: alias,
      missing: !role || !!b?.missing,
      ...(id ? { detail: id, opens: { kind: 'agents', id } } : {}),
      ...(b?.binding ? { binding: b.binding } : {}),
      ...(b?.instance ? { instance: b.instance } : {}),
      ...(b?.driver ? { driver: b.driver } : {}),
    });
  }
  const named = (field: unknown, kind: ArmKind, configKind: string) => {
    for (const [alias, ref] of entries(field)) {
      const id = idOf(ref);
      arms.push({
        key: `${kind}:${alias}`,
        kind,
        label: alias,
        missing: !resolve(configs, configKind, ref),
        ...(id ? { detail: id, opens: { kind: configKind, id } } : {}),
      });
    }
  };
  named(recipe.workflowBindings, 'workflow', 'workflows');
  named(recipe.skillBindings, 'skill', 'skills');
  named(object(recipe.research) ? recipe.research.search : undefined, 'search', 'searchRecipes');
  const allowed =
    object(recipe.permissions) && Array.isArray(recipe.permissions.allowedTools) ? recipe.permissions.allowedTools : [];
  const tools = allowed.filter((t): t is string => typeof t === 'string');
  if (tools.length)
    arms.push({
      key: 'tools',
      kind: 'tools',
      label: String(tools.length),
      tools: TOOL_GROUPS.map((group) => ({ group, names: tools.filter((t) => toolGroup(t) === group) })).filter(
        (g) => g.names.length,
      ),
    });

  // The provider tools the primary model declares; each needs a grant in the Recipe.
  const primary = own
    ? resolve(configs, 'bindings', firstModel(resolve(configs, 'routes', recipe.modelRoute)))
    : resolve(configs, 'bindings', recipe.modelBinding);
  const declared = (
    object(primary?.parameters) && Array.isArray(primary.parameters.tools) ? primary.parameters.tools : []
  )
    .map(declaredToolName)
    .filter((name): name is string => !!name);
  if (declared.length) {
    const driver =
      typeof primary?.driver === 'string' ? primary.driver : resolve(configs, 'instances', primary?.instance)?.driver;
    const grants =
      object(recipe.permissions) && Array.isArray(recipe.permissions.nativeTools) ? recipe.permissions.nativeTools : [];
    const providerTools = declared.map((name) => ({
      name,
      granted: grants.some((g) => object(g) && g.tool === name && (driver === undefined || g.driver === driver)),
    }));
    arms.push({
      key: 'providerTools',
      kind: 'providerTools',
      label: String(declared.length),
      missing: providerTools.some((tool) => !tool.granted),
      providerTools,
      // The primary model's instance runs them; it is already drawn above the body.
      ...(main.binding ? { opens: main.binding, binding: main.binding } : {}),
    });
  }

  // Instances on shelves by resource group; the body's shelf first, then in order of appearance.
  const order = [body.instance, ...arms.map((a) => a.instance)].filter((id): id is string => !!id);
  const shelves: Shelf[] = [];
  for (const id of new Set(order)) {
    const config = resolve(configs, 'instances', id);
    const group = typeof config?.resourceGroup === 'string' ? config.resourceGroup : id;
    const node: InstanceNode = {
      id,
      name: instanceName(config ?? { id }).label,
      revision: Number(config?.revision ?? 0),
      driver: typeof config?.driver === 'string' ? config.driver : '',
      endpoint: typeof config?.endpoint === 'string' ? config.endpoint : '',
      group,
    };
    const shelf = shelves.find((s) => s.group === group);
    if (shelf) shelf.instances.push(node);
    else shelves.push({ group, instances: [node] });
  }
  // The body's instance sits mid-row on the middle shelf, so the body reaches it between its tentacles.
  const home = shelves.findIndex((s) => s.instances.some((n) => n.id === body.instance));
  if (home >= 0) {
    const [shelf] = shelves.splice(home, 1);
    const node = shelf!.instances.find((n) => n.id === body.instance)!;
    const others = shelf!.instances.filter((n) => n !== node);
    others.splice(Math.floor(others.length / 2), 0, node);
    shelves.splice(Math.floor(shelves.length / 2), 0, { group: shelf!.group, instances: others });
  }
  return { body, ...arrange(arms, shelves, body.instance), shelves };
}

/**
 * Arms reaching an instance follow the order of the instances so tentacles rarely cross; those reaching the body's
 * instance or one before it go left of the body's own tentacle. Arms without an instance fill the shorter side.
 */
function arrange(arms: Arm[], shelves: Shelf[], home?: string): { arms: Arm[]; split: number } {
  const position = new Map(shelves.flatMap((s) => s.instances).map((n, i) => [n.id, i]));
  const pivot = home !== undefined ? (position.get(home) ?? -1) : -1;
  const reached = arms
    .filter((a) => a.instance !== undefined && position.has(a.instance))
    .sort((a, b) => position.get(a.instance!)! - position.get(b.instance!)!);
  const left = reached.filter((a) => position.get(a.instance!)! <= pivot),
    right = reached.filter((a) => position.get(a.instance!)! > pivot);
  const order: ArmKind[] = [
    'tools',
    'providerTools',
    'skill',
    'workflow',
    'memory',
    'search',
    'sourceMemory',
    'agent',
    'knowledge',
    'capability',
    'model',
  ];
  // Arms without an instance go by kind, each kind whole to the shorter side.
  const loose = arms.filter((a) => !reached.includes(a));
  for (const kind of order) {
    const group = loose.filter((a) => a.kind === kind);
    if (!group.length) continue;
    if (left.length <= right.length) left.unshift(...group);
    else right.push(...group);
  }
  return { arms: [...left, ...right], split: left.length };
}

/** Calls counted per gateway target, by target kind and binding ID. */
export type Calls = Map<string, number>;
export const targetKey = (target: Target) => `${target.kind}:${target.id}`;
/** Counts distinct calls of usage-ledger attempts per decision target. */
export function countCalls(items: readonly unknown[], into: Calls = new Map(), seen = new Set<string>()): Calls {
  for (const item of items) {
    if (!object(item) || !object(item.attempt) || !object(item.call)) continue;
    const decision = item.attempt.decision;
    const target = object(decision) && object(decision.target) ? decision.target.target : undefined;
    if (!object(target) || (target.kind !== 'model' && target.kind !== 'capability')) continue;
    const id = idOf(target.reference);
    const call = item.call.callId;
    if (!id || typeof call !== 'string') continue;
    const key = targetKey({ kind: target.kind, id });
    if (seen.has(`${key}\u0000${call}`)) continue;
    seen.add(`${key}\u0000${call}`);
    into.set(key, (into.get(key) ?? 0) + 1);
  }
  return into;
}
/** Tentacle width at the body for a number of calls; an unused tentacle stays visible. */
export const armWidth = (calls: number) => 1.5 + 3 * Math.log10(1 + calls);
