import type { ServiceDirectory } from '@armillary/protocol';
import type { DeviceView, DriverManifest, WorkflowNodeManifest, ResearchCapabilities } from '@armillary/protocol';
import { configTypes, configDefinitions } from '../../configSchemas.ts';
import { object, at, referenced } from './editor.ts';
import { effective, memberBase, members } from './family.ts';
import { layerPath, modelDriver, modelSchema } from './model.ts';
import type { Data, Kind, Path } from './editor.ts';
import { knowledgeSchema } from './knowledge.ts';
export type Schema = boolean | Data;
export interface Schemas {
  schema: Schema;
  root: Schema;
}
export interface Catalog {
  directory?: ServiceDirectory;
  promptLanguageVariants?: boolean;
  configs: Record<Kind, Data[]>;
  /** The newest revision of every gateway route, which a recipe names as its primary model. */
  routes?: Data[];
  /** The newest revision of every gateway policy, which a route names. */
  policies?: Data[];
  tools?: import('@armillary/protocol').ToolDefinition[];
  drivers: DriverManifest[];
  nodes?: WorkflowNodeManifest[];
  research?: ResearchCapabilities | null;
  /** The devices a recipe can be given. */
  devices?: DeviceView[];
  /** The computer screens, and the computers known only by name. */
  screens?: import('@armillary/protocol').ScreenTargets;
  phones?: import('@armillary/protocol').PhoneResource[];
}
export function base(kind: Kind): Schemas {
  const root = { $defs: configDefinitions };
  const schema = configDefinitions[configTypes[kind]] as Schema;
  // The mode switch and configurationIssues enforce AgentDefinition's tool
  // conditional. The unmodified contract still governs publication.
  if (kind === 'Agents' && object(schema)) {
    const { if: condition, then: limits, ...fields } = schema;
    return { root, schema: fields };
  }
  return { root, schema };
}
export function resolve(schema: Schema, root: Schema): Schema {
  const seen = new Set<unknown>();
  while (object(schema) && typeof schema.$ref === 'string') {
    if (!schema.$ref.startsWith('#/') || seen.has(schema.$ref) || seen.size > 12) return {};
    // Sibling constraints may materially change the shape: preserve JSON fallback.
    if (Object.keys(schema).some((k) => !['$ref', '$defs', '$schema', 'title', 'description'].includes(k))) return {};
    seen.add(schema.$ref);
    const path = schema.$ref
      .slice(2)
      .split('/')
      .map((v) => v.replaceAll('~1', '/').replaceAll('~0', '~'));
    const next = at(root, path);
    if (!object(next) && typeof next !== 'boolean') return {};
    schema = next;
  }
  return schema;
}
export function specialized(kind: Kind, body: Data, catalog: Catalog, path: Path, current: Schemas): Schemas {
  const model = modelSchema(kind, body, catalog, path);
  if (model !== undefined) return { schema: model, root: model };
  if (
    kind === 'Workflows' &&
    path.length === 3 &&
    path[0] === 'Nodes' &&
    typeof path[1] === 'number' &&
    path[2] === 'Config'
  ) {
    const node = Array.isArray(body.Nodes) ? body.Nodes[path[1]] : undefined;
    const schema = object(node) ? catalog.nodes?.find((m) => m.Kind === node.Kind)?.ConfigSchema : undefined;
    return object(schema) || typeof schema === 'boolean' ? { schema, root: schema } : current;
  }
  if (kind === 'SearchRecipes' && path.length === 1 && path[0] === 'NativeParameters' && object(body.Instance)) {
    const instance = referenced(catalog.configs.SearchInstances, body.Instance);
    const schema = catalog.research?.Providers.find((p) => p.Id === instance?.Provider)?.ParametersSchema;
    return object(schema) || typeof schema === 'boolean' ? { schema, root: schema } : current;
  }
  if (path.length !== 1 || path[0] !== 'Parameters') return current;
  let schema: unknown;
  if (kind === 'CapabilityBindings' && object(body.Capability)) {
    const named = object(body.Instance) ? body.Instance.Id : undefined;
    const instance = catalog.configs.Instances.find((v) => v.Id === named);
    schema =
      knowledgeSchema(body.Driver ?? instance?.Driver) ??
      referenced(catalog.configs.Capabilities, body.Capability)?.ParametersSchema;
  }
  if (kind === 'Instances') schema = modelDriver(kind, body, catalog)?.InstanceParametersSchema;
  if (kind === 'Bindings') schema = modelDriver(kind, body, catalog)?.ModelParametersSchema;
  return object(schema) || typeof schema === 'boolean' ? { schema, root: schema } : current;
}
/** What a reference field names: a configuration kind, or a gateway route. */
export type Referenced = Kind | 'Routes' | 'Policies';
export function reference(kind: Kind, path: Path): Referenced | undefined {
  if (
    kind.endsWith('Settings') &&
    path.length === 2 &&
    ['SkillBindings', 'CapabilityBindings'].includes(String(path[0]))
  )
    return reference('Recipes', path);
  if (kind === 'RecipeFamilies' && path[0] === 'Root') return reference('Recipes', path.slice(1));
  if (kind === 'Bindings' && path.join('/') === 'Recipe/CandidateSelection/Binding') return 'Bindings';
  if (kind === 'Bindings' && path.join('/') === 'Recipe/CandidateSelection/Prompt') return 'Prompts';
  if (kind === 'SearchInstances' && path.length === 1 && path[0] === 'Scope') return 'ResearchScopes';
  if (kind === 'SearchRecipes' && path.length === 1 && path[0] === 'Instance') return 'SearchInstances';
  if (kind === 'Recipes' && path.length === 2 && path[0] === 'Research' && path[1] === 'FetchScope')
    return 'ResearchScopes';
  if (kind === 'Recipes' && path.length === 3 && path[0] === 'Research' && path[1] === 'Search') return 'SearchRecipes';
  if (
    (kind === 'Recipes' || kind === 'Agents') &&
    path.length === 4 &&
    path[0] === 'SourceMemory' &&
    path[1] === 'Bindings' &&
    path[3] === 'Archive'
  )
    return 'MemoryArchives';
  if (kind === 'Agents' && path.length === 2 && path[0] === 'SourceMemoryPrompt' && path[1] === 'Reference')
    return 'Prompts';
  if (kind === 'Recipes' && path.length === 3 && path[0] === 'Agents' && path[1] === 'Bindings') return 'Agents';
  if (kind === 'Agents' && path.length === 2 && path[0] === 'Prompt' && path[1] === 'Reference') return 'Prompts';
  if (kind === 'Recipes' && path.length === 2 && path[0] === 'SkillBindings') return 'Skills';
  if (kind === 'Recipes' && path.length === 2 && path[0] === 'ModelBindings') return 'Bindings';
  if (kind === 'Recipes' && path.length === 2 && path[0] === 'Compaction' && path[1] === 'SummaryRoute')
    return 'Routes';
  if (path.length === 1) {
    if (path[0] === 'Instance') return 'Instances';
    if (path[0] === 'Capability') return 'Capabilities';
    if (path[0] === 'ModelRoute') return 'Routes';
    if (path[0] === 'Policy') return 'Policies';
    if (path[0] === 'Route') return 'Routes';
  }
  // A gateway route's model candidates name bindings.
  if (path.length === 4 && path[0] === 'Candidates' && path[2] === 'Target' && path[3] === 'Reference')
    return 'Bindings';
  if (kind === 'Recipes' && path.length === 2 && path[0] === 'WorkflowBindings') return 'Workflows';
  if (kind === 'Recipes' && path.length === 2 && path[0] === 'CapabilityBindings') return 'CapabilityBindings';
  if (kind === 'Recipes' && path.length === 3 && path[0] === 'Prompts' && path[2] === 'Reference') return 'Prompts';
  return undefined;
}
export function shape(schema: Schema): string {
  if (
    !object(schema) ||
    ['anyOf', 'not', 'if', 'dependentSchemas', 'patternProperties', 'unevaluatedProperties', 'prefixItems'].some((k) =>
      Object.hasOwn(schema, k),
    )
  )
    return 'json';
  // Bounds and presence-only alternatives constrain existing fields without
  // introducing another shape. Keep those controls; publication validates the
  // complete schema in Host. Shape-changing branches retain JSON fallback.
  if (
    Object.hasOwn(schema, 'allOf') &&
    !(
      schema.type === 'object' &&
      object(schema.properties) &&
      Array.isArray(schema.allOf) &&
      schema.allOf.every((s) => restriction(s, schema.properties as Data))
    )
  )
    return 'json';
  if (Object.hasOwn(schema, 'oneOf') && !presenceAlternatives(schema)) return 'json';
  if (Array.isArray(schema.enum)) return 'enum';
  const type = schema.type;
  return typeof type === 'string' && ['string', 'number', 'integer', 'boolean', 'object', 'array'].includes(type)
    ? type
    : 'json';
}
function restriction(value: unknown, properties: Data): boolean {
  return (
    object(value) &&
    Object.entries(value).every(([key, v]) => {
      if (['if', 'then', 'else'].includes(key)) return restriction(v, properties);
      if (key === 'required')
        return Array.isArray(v) && v.every((k) => typeof k === 'string' && Object.hasOwn(properties, k));
      if (key === 'properties')
        return (
          object(v) &&
          Object.entries(v).every(
            ([name, limits]) =>
              Object.hasOwn(properties, name) &&
              object(limits) &&
              (Object.keys(limits).every((k) =>
                ['const', 'enum', 'minimum', 'maximum', 'minLength', 'maxLength'].includes(k),
              ) ||
                // A local schema on an existing free JSON field keeps the parent's controls.
                // The field's configured manifest supplies its own form; Host validates all branches.
                (object(properties[name]) &&
                  Object.keys(properties[name] as Data).length === 0 &&
                  Object.keys(limits).length === 1 &&
                  typeof limits.$ref === 'string' &&
                  limits.$ref.startsWith('#/$defs/'))),
          )
        );
      return false;
    })
  );
}
function presenceAlternatives(schema: Data): boolean {
  const properties = schema.properties;
  return (
    schema.type === 'object' &&
    object(properties) &&
    Array.isArray(schema.oneOf) &&
    schema.oneOf.every(
      (v) =>
        object(v) &&
        Object.keys(v).length === 1 &&
        Array.isArray(v.required) &&
        v.required.every((k) => typeof k === 'string' && Object.hasOwn(properties, k)),
    )
  );
}
export function initial(schema: Schema, root: Schema, depth = 0): unknown {
  if (depth > 8) return null;
  const s = resolve(schema, root);
  if (!object(s)) return null;
  if (Object.hasOwn(s, 'default')) return structuredClone(s.default);
  if (Array.isArray(s.enum)) return s.enum[0] ?? null;
  switch (shape(s)) {
    case 'string':
      return '';
    case 'boolean':
      return false;
    case 'number':
    case 'integer':
      return typeof s.minimum === 'number' ? s.minimum : 0;
    case 'array':
      return [];
    case 'object':
      return Object.fromEntries(
        (Array.isArray(s.required) ? s.required : [])
          .filter((k): k is string => typeof k === 'string')
          .map((k) => [k, initial(object(s.properties) ? (s.properties[k] as Schema) : {}, root, depth + 1)]),
      );
    default:
      return null;
  }
}
export function initialConfig(kind: Kind): Data {
  const s = base(kind);
  const value = initial(s.schema, s.root) as Data;
  if (kind === 'Agents') {
    value.InheritTools = {};
    value.Tools = [];
  }
  if (kind === 'GlobalSettings') value.Id = 'Global';
  if (kind === 'Prompts') value.Content = '';
  value.Parameters = Object.hasOwn(value, 'Parameters') ? {} : value.Parameters;
  if (value.Parameters === undefined) delete value.Parameters;
  return value;
}
/** A usability check only. The Host validates full dynamic schemas on publication. */
export function issues(schema: Schema, root: Schema, value: unknown, path: Path = [], depth = 0): Path[] {
  if (depth > 10) return [];
  const resolved = resolve(schema, root);
  if (resolved === false) return [path];
  if (!object(resolved)) return [];
  const type = shape(resolved);
  if (type === 'json') return [];
  if (type === 'enum')
    return (resolved.enum as unknown[]).some((v) => JSON.stringify(v) === JSON.stringify(value)) ? [] : [path];
  if (type === 'object') {
    if (!object(value)) return [path];
    const required = Array.isArray(resolved.required) ? resolved.required : [],
      props = object(resolved.properties) ? resolved.properties : {};
    const errors = required
      .filter((k): k is string => typeof k === 'string' && !Object.hasOwn(value, k))
      .map((k) => [...path, k]);
    if (
      presenceAlternatives(resolved) &&
      (resolved.oneOf as Array<{ required: string[] }>).filter((s) => s.required.every((k) => Object.hasOwn(value, k)))
        .length !== 1
    )
      errors.push(path);
    for (const [k, v] of Object.entries(value)) {
      if (Object.hasOwn(props, k)) errors.push(...issues(props[k] as Schema, root, v, [...path, k], depth + 1));
      else if (resolved.additionalProperties === false) errors.push([...path, k]);
      else if (object(resolved.additionalProperties))
        errors.push(...issues(resolved.additionalProperties, root, v, [...path, k], depth + 1));
    }
    if (typeof resolved.maxProperties === 'number' && Object.keys(value).length > resolved.maxProperties)
      errors.push(path);
    return errors;
  }
  if (type === 'array')
    return !Array.isArray(value)
      ? [path]
      : (typeof resolved.minItems === 'number' && value.length < resolved.minItems) ||
          (typeof resolved.maxItems === 'number' && value.length > resolved.maxItems)
        ? [path]
        : value.flatMap((v, i) => issues((resolved.items ?? {}) as Schema, root, v, [...path, i], depth + 1));
  if (type === 'string')
    return typeof value !== 'string' ||
      (typeof resolved.minLength === 'number' && [...value].length < resolved.minLength) ||
      (typeof resolved.maxLength === 'number' && [...value].length > resolved.maxLength)
      ? [path]
      : [];
  if (type === 'boolean') return typeof value === 'boolean' ? [] : [path];
  if (
    typeof value !== 'number' ||
    !Number.isFinite(value) ||
    (type === 'integer' && !Number.isSafeInteger(value)) ||
    (typeof resolved.minimum === 'number' && value < resolved.minimum) ||
    (typeof resolved.maximum === 'number' && value > resolved.maximum)
  )
    return [path];
  return [];
}
export function configurationIssues(kind: Kind, body: Data, catalog: Catalog): Path[] {
  const s = base(kind),
    errors = issues(s.schema, s.root, body);
  function requireRoute(recipe: Data, path: Path) {
    if (!object(recipe.ModelRoute)) errors.push([...path, 'ModelRoute']);
    if (Object.hasOwn(recipe, 'ModelBinding')) errors.push([...path, 'ModelBinding']);
  }
  if (kind === 'Agents' && object(body.InheritTools)) {
    if (!Array.isArray(body.Tools) || body.Tools.length || 'NativeTools' in body || 'SkillAliases' in body)
      errors.push(['Tools']);
    const names = body.InheritTools.Exclude;
    if (
      Array.isArray(names) &&
      (names.length > 256 ||
        new Set(names).size !== names.length ||
        names.some((name) => typeof name !== 'string' || !/^\S+$/u.test(name) || [...name].length > 128))
    )
      errors.push(['InheritTools', 'Exclude']);
  }
  if (kind === 'Recipes' || kind === 'Agents') requireRoute(body, []);
  if (kind === 'RecipeFamilies') {
    for (const { name } of members(body)) requireRoute(effective(body, name), memberBase(name));
  }
  if (kind === 'Prompts' && object(body.Variants)) {
    const tags = Object.keys(body.Variants);
    if (
      !catalog.promptLanguageVariants ||
      !tags.length ||
      new Set(tags.map((t) => t.toLowerCase())).size !== tags.length
    )
      errors.push(['Variants']);
    for (const [tag, text] of Object.entries(body.Variants)) {
      if (typeof text !== 'string' || !text.trim()) errors.push(['Variants', tag]);
    }
  }
  if (kind === 'RecipeFamilies') {
    for (const member of ['Root', ...Object.keys(object(body.Branches) ? body.Branches : {})]) {
      for (const issue of promptReferenceIssues('Recipes', effective(body, member), catalog)) {
        errors.push([...(member === 'Root' ? ['Root'] : ['Branches', member]), ...issue]);
      }
    }
  } else errors.push(...promptReferenceIssues(kind, body, catalog));
  const layer = layerPath(kind);
  if (layer && object(at(body, layer)) && Object.hasOwn(at(body, layer) as Data, 'Aliases')) {
    const path = [...layer, 'Aliases'],
      schema = modelSchema(kind, body, catalog, path) ?? {};
    errors.push(...issues(schema, schema, at(body, path), path));
  }
  if (Object.hasOwn(body, 'Parameters')) {
    const p = specialized(kind, body, catalog, ['Parameters'], { schema: {}, root: {} });
    errors.push(...issues(p.schema, p.root, body.Parameters, ['Parameters']));
  }
  if (kind === 'SearchRecipes') {
    const p = specialized(kind, body, catalog, ['NativeParameters'], { schema: {}, root: {} });
    errors.push(...issues(p.schema, p.root, body.NativeParameters, ['NativeParameters']));
  }
  if (kind === 'Workflows' && Array.isArray(body.Nodes))
    body.Nodes.forEach((node, i) => {
      if (object(node)) {
        const path: Path = ['Nodes', i, 'Config'],
          p = specialized(kind, body, catalog, path, { schema: {}, root: {} });
        errors.push(...issues(p.schema, p.root, node.Config, path));
      }
    });
  return errors;
}

export function newest(items: readonly Data[]): Data[] {
  const latest = new Map<unknown, Data>();
  for (const item of items) {
    const top = latest.get(item.Id);
    if (!top || Number(item.Revision) > Number(top.Revision)) latest.set(item.Id, item);
  }
  return [...latest.values()];
}

/** A later disabled revision withdraws a route from new recipe choices. */
export function modelRouteChoices(routes: readonly Data[]) {
  return newest(routes).filter(
    (route) =>
      route.Enabled === true &&
      object(route.Requirements) &&
      Array.isArray(route.Requirements.Capabilities) &&
      route.Requirements.Capabilities.includes('Chat') &&
      Array.isArray(route.Candidates) &&
      route.Candidates.length > 0 &&
      route.Candidates.every(
        (candidate) => object(candidate) && object(candidate.Target) && candidate.Target.Kind === 'Model',
      ),
  );
}

function promptReferenceIssues(kind: Kind, body: Data, catalog: Catalog): Path[] {
  const paths: Path[] =
    kind === 'Recipes'
      ? Object.keys(object(body.Prompts) ? body.Prompts : {}).map((p) => ['Prompts', p, 'Reference'])
      : kind === 'Agents'
        ? [
            ['Prompt', 'Reference'],
            ['SourceMemoryPrompt', 'Reference'],
          ]
        : kind === 'Bindings'
          ? [['Recipe', 'CandidateSelection', 'Prompt']]
          : [];
  return paths
    .filter((path) => {
      const ref = at(body, path);
      if (!object(ref)) return false;
      // A reference names its prompt by ID: the newest revision, or the one a frozen copy names.
      const prompt = referenced(catalog.configs.Prompts, ref);
      if (object(prompt?.Variants)) {
        const tags = Object.keys(prompt.Variants);
        if (ref.Language === undefined) return tags.length !== 1;
        return (
          !catalog.promptLanguageVariants ||
          !tags.some((tag) => tag.toLowerCase() === String(ref.Language).toLowerCase())
        );
      }
      return ref.Language !== undefined;
    })
    .map((path) => [...path, 'Language']);
}
