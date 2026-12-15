import { inheritedTools } from '../agents/toolInheritance.ts';
import type { ToolDefinition, NativeToolPermission } from '@armillary/protocol';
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
  kind: 'Model' | 'Capability';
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
  target?: Target;
  /** The backend instance serving the binding. */
  instance?: string;
  /** A named configuration with no published version. */
  missing?: boolean;
  /** Tools by group, for the tools arm. */
  inherited?: boolean;
  skills?: string[];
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
  const id = object(ref) ? ref.Id : typeof ref === 'string' ? ref : undefined;
  if (typeof id !== 'string') return undefined;
  const versions = (configs[kind] ?? []).filter((item): item is Data => object(item) && item.Id === id);
  if (!versions.length) return undefined;
  return versions.reduce((top, item) => (Number(item.Revision) > Number(top.Revision) ? item : top));
}
const idOf = (ref: unknown): string | undefined =>
  object(ref) && typeof ref.Id === 'string' ? ref.Id : typeof ref === 'string' ? ref : undefined;
const entries = (value: unknown): [string, unknown][] => (object(value) ? Object.entries(value) : []);

export const TOOL_GROUPS = [
  'Files',
  'Execution',
  'Capabilities',
  'Memory',
  'Agents',
  'Schedule',
  'Web',
  'Other',
] as const;
export type ToolGroup = (typeof TOOL_GROUPS)[number];
export function toolGroup(name: string): ToolGroup {
  if (['Read', 'InspectFile', 'Write', 'Edit', 'Glob', 'Grep'].includes(name)) return 'Files';
  if (name === 'Exec' || /Job$/.test(name)) return 'Execution';
  if (name === 'CallCapability' || name === 'Skill') return 'Capabilities';
  if (name.startsWith('Memory')) return 'Memory';
  if (/^(Agent|Team)/.test(name)) return 'Agents';
  if (name.startsWith('Cron')) return 'Schedule';
  if (name.startsWith('Web')) return 'Web';
  return 'Other';
}

/** A model binding's instance and model, as an arm continues to them. */
function modelBinding(configs: Configs, ref: unknown) {
  const binding = resolve(configs, 'Bindings', ref);
  const id = idOf(ref);
  return {
    missing: !binding,
    ...(id
      ? {
          binding: { kind: 'Bindings', id, ...modelName(binding?.ProviderModel) },
          target: { kind: 'Model', id } as Target,
        }
      : {}),
    ...instanceOf(binding),
  };
}
function capabilityBinding(configs: Configs, ref: unknown) {
  const binding = resolve(configs, 'CapabilityBindings', ref);
  const id = idOf(ref);
  return {
    missing: !binding,
    ...(id
      ? {
          binding: { kind: 'CapabilityBindings', id, ...modelName(binding?.Model) },
          target: { kind: 'Capability', id } as Target,
        }
      : {}),
    ...(binding && idOf(binding.Capability) ? { detail: idOf(binding.Capability)! } : {}),
    ...instanceOf(binding),
  };
}
const modelName = (model: unknown) => (typeof model === 'string' ? { model } : {});
const instanceOf = (binding: Data | undefined) => {
  const id = idOf(binding?.Instance);
  return {
    ...(id ? { instance: id } : {}),
  };
};

/** The model a route serves first: the lowest priority value, then the candidate ID. */
function firstModel(route: Data | undefined): unknown {
  const models = (Array.isArray(route?.Candidates) ? route.Candidates : [])
    .filter((c): c is Data => object(c) && object(c.Target) && c.Target.Kind === 'Model')
    .sort((a, b) => Number(a.Priority) - Number(b.Priority) || String(a.Id).localeCompare(String(b.Id)));
  return object(models[0]?.Target) ? models[0].Target.Reference : undefined;
}

export function compose(recipe: Data, configs: Configs): Composition {
  const own = idOf(recipe.ModelRoute);
  const main = modelBinding(configs, firstModel(resolve(configs, 'Routes', recipe.ModelRoute)));
  const selected =
    object(recipe.ModelSelection) && Array.isArray(recipe.ModelSelection.Routes) ? recipe.ModelSelection.Routes : [];
  const body: Body = {
    missing: main.missing,
    ...(own ? { route: own } : {}),
    switchable: [...new Set(selected.filter((r): r is string => typeof r === 'string' && r !== own))],
    alternatives: [],
    ...(main.binding ? { binding: main.binding.id, target: main.target } : {}),
    ...(main.binding?.model ? { model: main.binding.model } : {}),
    ...(main.instance ? { instance: main.instance } : {}),
  };
  body.alternatives = body.switchable.map((route) => {
    const b = modelBinding(configs, firstModel(resolve(configs, 'Routes', route)));
    return {
      route,
      missing: b.missing,
      ...(b.binding?.model ? { model: b.binding.model } : {}),
      ...(b.instance ? { instance: b.instance } : {}),
    };
  });
  const arms: Arm[] = [];
  for (const [alias, ref] of entries(recipe.ModelBindings)) {
    const b = modelBinding(configs, ref);
    arms.push({ key: `model:${alias}`, kind: 'model', label: alias, ...b, ...(b.binding ? { opens: b.binding } : {}) });
  }
  for (const [alias, ref] of entries(recipe.CapabilityBindings)) {
    const b = capabilityBinding(configs, ref);
    arms.push({
      key: `capability:${alias}`,
      kind: b.detail === RETRIEVAL ? 'knowledge' : 'capability',
      label: alias,
      ...b,
      ...(b.binding ? { opens: b.binding } : {}),
    });
  }
  const memory = object(recipe.SourceMemory) ? recipe.SourceMemory.Bindings : undefined;
  for (const [name, binding] of entries(memory)) {
    if (!object(binding)) continue;
    const archive = idOf(binding.Archive);
    const plan = object(binding.Recall) && object(binding.Recall.Plan) ? binding.Recall.Plan : undefined;
    const rerank = plan?.Rerank ? capabilityBinding(configs, plan.Rerank) : undefined;
    arms.push({
      key: `sourceMemory:${name}`,
      kind: 'sourceMemory',
      label: name,
      ...(archive ? { detail: archive, opens: { kind: 'MemoryArchives', id: archive } } : {}),
      missing: !resolve(configs, 'MemoryArchives', binding.Archive) || !!rerank?.missing,
      ...(rerank?.binding ? { binding: rerank.binding, target: rerank.target! } : {}),
      ...(rerank?.instance ? { instance: rerank.instance } : {}),
    });
  }
  const spaces = object(recipe.Memory) ? recipe.Memory.Bindings : undefined;
  for (const [name, binding] of entries(spaces)) {
    const space = object(binding) ? idOf(binding.Space) : undefined;
    arms.push({
      key: `memory:${name}`,
      kind: 'memory',
      label: name,
      missing: !object(binding) || !resolve(configs, 'MemorySpaces', binding.Space),
      ...(space ? { detail: space, opens: { kind: 'MemorySpaces', id: space } } : {}),
    });
  }
  const allowed =
    object(recipe.Permissions) && Array.isArray(recipe.Permissions.AllowedTools) ? recipe.Permissions.AllowedTools : [];
  const tools = allowed.filter((t): t is string => typeof t === 'string');
  const roles = object(recipe.Agents) ? recipe.Agents.Bindings : undefined;
  for (const [alias, ref] of entries(roles)) {
    const role = resolve(configs, 'Agents', ref);
    const id = idOf(ref);
    const b = role ? modelBinding(configs, firstModel(resolve(configs, 'Routes', role.ModelRoute))) : undefined;
    const parentNative =
      object(recipe.Permissions) && Array.isArray(recipe.Permissions.NativeTools) ? recipe.Permissions.NativeTools : [];
    const inherited =
      role && object(role.InheritTools)
        ? inheritedTools(
            { Exclude: Array.isArray(role.InheritTools.Exclude) ? role.InheritTools.Exclude : [] },
            Array.isArray(role.Delegates) ? role.Delegates : [],
            (configs.ToolDefinitions ?? []) as ToolDefinition[],
            tools,
            parentNative,
            object(recipe.SkillBindings) ? recipe.SkillBindings : {},
          )
        : undefined;
    const names: string[] = inherited?.names ?? (Array.isArray(role?.Tools) ? role.Tools : []);
    const grants: NativeToolPermission[] =
      inherited?.nativeTools ?? (Array.isArray(role?.NativeTools) ? role.NativeTools : []);
    arms.push({
      key: `agent:${alias}`,
      kind: 'agent',
      inherited: !!inherited,
      tools: TOOL_GROUPS.map((group) => ({ group, names: names.filter((name) => toolGroup(name) === group) })).filter(
        (group) => group.names.length,
      ),
      skills: inherited ? Object.keys(inherited.skills) : Array.isArray(role?.SkillAliases) ? role.SkillAliases : [],
      providerTools: grants.map((grant) => ({ name: grant.Tool, granted: true })),
      label: alias,
      missing: !role || !!b?.missing,
      ...(id ? { detail: id, opens: { kind: 'Agents', id } } : {}),
      ...(b?.binding ? { binding: b.binding } : {}),
      ...(b?.instance ? { instance: b.instance } : {}),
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
  named(recipe.WorkflowBindings, 'workflow', 'Workflows');
  named(recipe.SkillBindings, 'skill', 'Skills');
  named(object(recipe.Research) ? recipe.Research.Search : undefined, 'search', 'SearchRecipes');
  if (tools.length)
    arms.push({
      key: 'Tools',
      kind: 'tools',
      label: String(tools.length),
      tools: TOOL_GROUPS.map((group) => ({ group, names: tools.filter((t) => toolGroup(t) === group) })).filter(
        (g) => g.names.length,
      ),
    });

  // The provider tools the primary model declares; each needs a grant in the Recipe.
  const primary = resolve(configs, 'Bindings', firstModel(resolve(configs, 'Routes', recipe.ModelRoute)));
  const declared = (
    object(primary?.Parameters) && Array.isArray(primary.Parameters.tools) ? primary.Parameters.tools : []
  )
    .map(declaredToolName)
    .filter((name): name is string => !!name);
  if (declared.length) {
    const driver = resolve(configs, 'Instances', primary?.Instance)?.Driver;
    const grants =
      object(recipe.Permissions) && Array.isArray(recipe.Permissions.NativeTools) ? recipe.Permissions.NativeTools : [];
    const providerTools = declared.map((name) => ({
      name,
      granted: grants.some((g) => object(g) && g.Tool === name && (driver === undefined || g.Driver === driver)),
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
    const config = resolve(configs, 'Instances', id);
    const group = typeof config?.ResourceGroup === 'string' ? config.ResourceGroup : id;
    const node: InstanceNode = {
      id,
      name: instanceName(config ?? { Id: id }).label,
      revision: Number(config?.Revision ?? 0),
      driver: typeof config?.Driver === 'string' ? config.Driver : '',
      endpoint: typeof config?.Endpoint === 'string' ? config.Endpoint : '',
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
    if (!object(item) || !object(item.Attempt) || !object(item.Call)) continue;
    const decision = item.Attempt.Decision;
    const target = object(decision) && object(decision.Target) ? decision.Target.Target : undefined;
    if (!object(target) || (target.Kind !== 'Model' && target.Kind !== 'Capability')) continue;
    const id = idOf(target.Reference);
    const call = item.Call.CallId;
    if (!id || typeof call !== 'string') continue;
    const key = targetKey({ kind: target.Kind, id });
    if (seen.has(`${key}\u0000${call}`)) continue;
    seen.add(`${key}\u0000${call}`);
    into.set(key, (into.get(key) ?? 0) + 1);
  }
  return into;
}
/** Tentacle width at the body for a number of calls; an unused tentacle stays visible. */
export const armWidth = (calls: number) => 1.5 + 3 * Math.log10(1 + calls);
