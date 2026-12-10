import type { DriverManifest, WorkflowNodeManifest, ResearchCapabilities } from '@armillary/protocol';
import { configTypes, configDefinitions } from '../../configSchemas.ts';
import { object, at } from './editor.ts';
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
  promptLanguageVariants?: boolean;
  configs: Record<Kind, Data[]>;
  /** The newest revision of every gateway route, which a recipe names as its primary model. */
  routes?: Data[];
  /** The newest revision of every gateway policy, which a route names. */
  policies?: Data[];
  drivers: DriverManifest[];
  nodes?: WorkflowNodeManifest[];
  research?: ResearchCapabilities | null;
}
export function base(kind: Kind): Schemas {
  const root = { $defs: configDefinitions };
  return { root, schema: configDefinitions[configTypes[kind]] as Schema };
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
    kind === 'workflows' &&
    path.length === 3 &&
    path[0] === 'nodes' &&
    typeof path[1] === 'number' &&
    path[2] === 'config'
  ) {
    const node = Array.isArray(body.nodes) ? body.nodes[path[1]] : undefined;
    const schema = object(node) ? catalog.nodes?.find((m) => m.kind === node.kind)?.configSchema : undefined;
    return object(schema) || typeof schema === 'boolean' ? { schema, root: schema } : current;
  }
  if (kind === 'searchRecipes' && path.length === 1 && path[0] === 'nativeParameters' && object(body.instance)) {
    const instance = catalog.configs.searchInstances.find(
      (v) => v.id === (body.instance as Data).id && v.revision === (body.instance as Data).revision,
    );
    const schema = catalog.research?.providers.find((p) => p.id === instance?.provider)?.parametersSchema;
    return object(schema) || typeof schema === 'boolean' ? { schema, root: schema } : current;
  }
  if (path.length !== 1 || path[0] !== 'parameters') return current;
  let schema: unknown;
  if (kind === 'capabilityBindings' && object(body.capability)) {
    const named = object(body.instance) ? body.instance.id : undefined;
    const instance = catalog.configs.instances.find((v) => v.id === named);
    schema =
      knowledgeSchema(body.driver ?? instance?.driver) ??
      catalog.configs.capabilities.find(
        (v) => v.id === (body.capability as Data).id && v.revision === (body.capability as Data).revision,
      )?.parametersSchema;
  }
  if (kind === 'instances') schema = modelDriver(kind, body, catalog)?.instanceParametersSchema;
  if (kind === 'bindings') schema = modelDriver(kind, body, catalog)?.modelParametersSchema;
  return object(schema) || typeof schema === 'boolean' ? { schema, root: schema } : current;
}
/** What a reference field names: a configuration kind, or a gateway route. */
export type Referenced = Kind | 'routes' | 'policies';
export function reference(kind: Kind, path: Path): Referenced | undefined {
  if (kind === 'recipeFamilies' && path[0] === 'root') return reference('recipes', path.slice(1));
  if (kind === 'bindings' && path.join('/') === 'recipe/candidateSelection/binding') return 'bindings';
  if (kind === 'bindings' && path.join('/') === 'recipe/candidateSelection/prompt') return 'prompts';
  if (kind === 'searchInstances' && path.length === 1 && path[0] === 'scope') return 'researchScopes';
  if (kind === 'searchRecipes' && path.length === 1 && path[0] === 'instance') return 'searchInstances';
  if (kind === 'recipes' && path.length === 2 && path[0] === 'research' && path[1] === 'fetchScope')
    return 'researchScopes';
  if (kind === 'recipes' && path.length === 3 && path[0] === 'research' && path[1] === 'search') return 'searchRecipes';
  if (
    (kind === 'recipes' || kind === 'agents') &&
    path.length === 4 &&
    path[0] === 'sourceMemory' &&
    path[1] === 'bindings' &&
    path[3] === 'archive'
  )
    return 'memoryArchives';
  if (kind === 'agents' && path.length === 2 && path[0] === 'sourceMemoryPrompt' && path[1] === 'reference')
    return 'prompts';
  if (kind === 'recipes' && path.length === 3 && path[0] === 'agents' && path[1] === 'bindings') return 'agents';
  if (kind === 'agents' && path.length === 2 && path[0] === 'prompt' && path[1] === 'reference') return 'prompts';
  if (kind === 'recipes' && path.length === 4 && path[0] === 'memory' && path[1] === 'bindings' && path[3] === 'space')
    return 'memorySpaces';
  if (kind === 'recipes' && path.length === 2 && path[0] === 'skillBindings') return 'skills';
  if (kind === 'recipes' && path.length === 2 && path[0] === 'modelBindings') return 'bindings';
  if (kind === 'recipes' && path.length === 2 && path[0] === 'compaction' && path[1] === 'summaryRoute')
    return 'routes';
  if (path.length === 1) {
    if (path[0] === 'instance') return 'instances';
    if (path[0] === 'capability') return 'capabilities';
    if (path[0] === 'modelBinding') return 'bindings';
    if (path[0] === 'modelRoute') return 'routes';
    if (path[0] === 'policy') return 'policies';
    if (path[0] === 'route') return 'routes';
  }
  // A gateway route's model candidates name bindings.
  if (path.length === 4 && path[0] === 'candidates' && path[2] === 'target' && path[3] === 'reference')
    return 'bindings';
  if (kind === 'recipes' && path.length === 2 && path[0] === 'workflowBindings') return 'workflows';
  if (kind === 'recipes' && path.length === 2 && path[0] === 'capabilityBindings') return 'capabilityBindings';
  if (kind === 'recipes' && path.length === 3 && path[0] === 'prompts' && path[2] === 'reference') return 'prompts';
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
  if (kind === 'prompts') value.content = '';
  value.parameters = Object.hasOwn(value, 'parameters') ? {} : value.parameters;
  if (value.parameters === undefined) delete value.parameters;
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
    if (!object(recipe.modelRoute)) errors.push([...path, 'modelRoute']);
    if (Object.hasOwn(recipe, 'modelBinding')) errors.push([...path, 'modelBinding']);
  }
  if (kind === 'recipes' || kind === 'agents') requireRoute(body, []);
  if (kind === 'recipeFamilies') {
    for (const { name } of members(body)) requireRoute(effective(body, name), memberBase(name));
  }
  if (kind === 'prompts' && object(body.variants)) {
    const tags = Object.keys(body.variants);
    if (
      !catalog.promptLanguageVariants ||
      !tags.length ||
      new Set(tags.map((t) => t.toLowerCase())).size !== tags.length
    )
      errors.push(['variants']);
    for (const [tag, text] of Object.entries(body.variants)) {
      if (typeof text !== 'string' || !text.trim()) errors.push(['variants', tag]);
    }
  }
  if (kind === 'recipeFamilies') {
    for (const member of ['root', ...Object.keys(object(body.branches) ? body.branches : {})]) {
      for (const issue of promptReferenceIssues('recipes', effective(body, member), catalog)) {
        errors.push([...(member === 'root' ? ['root'] : ['branches', member]), ...issue]);
      }
    }
  } else errors.push(...promptReferenceIssues(kind, body, catalog));
  const layer = layerPath(kind);
  if (layer && object(at(body, layer)) && Object.hasOwn(at(body, layer) as Data, 'aliases')) {
    const path = [...layer, 'aliases'],
      schema = modelSchema(kind, body, catalog, path) ?? {};
    errors.push(...issues(schema, schema, at(body, path), path));
  }
  if (Object.hasOwn(body, 'parameters')) {
    const p = specialized(kind, body, catalog, ['parameters'], { schema: {}, root: {} });
    errors.push(...issues(p.schema, p.root, body.parameters, ['parameters']));
  }
  if (kind === 'searchRecipes') {
    const p = specialized(kind, body, catalog, ['nativeParameters'], { schema: {}, root: {} });
    errors.push(...issues(p.schema, p.root, body.nativeParameters, ['nativeParameters']));
  }
  if (kind === 'workflows' && Array.isArray(body.nodes))
    body.nodes.forEach((node, i) => {
      if (object(node)) {
        const path: Path = ['nodes', i, 'config'],
          p = specialized(kind, body, catalog, path, { schema: {}, root: {} });
        errors.push(...issues(p.schema, p.root, node.config, path));
      }
    });
  return errors;
}

export function newest(items: readonly Data[]): Data[] {
  const latest = new Map<unknown, Data>();
  for (const item of items) {
    const top = latest.get(item.id);
    if (!top || Number(item.revision) > Number(top.revision)) latest.set(item.id, item);
  }
  return [...latest.values()];
}

/** A later disabled revision withdraws a route from new recipe choices. */
export function modelRouteChoices(routes: readonly Data[]) {
  return newest(routes).filter(
    (route) =>
      route.enabled === true &&
      object(route.requirements) &&
      Array.isArray(route.requirements.capabilities) &&
      route.requirements.capabilities.includes('chat') &&
      Array.isArray(route.candidates) &&
      route.candidates.length > 0 &&
      route.candidates.every(
        (candidate) => object(candidate) && object(candidate.target) && candidate.target.kind === 'model',
      ),
  );
}

function promptReferenceIssues(kind: Kind, body: Data, catalog: Catalog): Path[] {
  const paths: Path[] =
    kind === 'recipes'
      ? Object.keys(object(body.prompts) ? body.prompts : {}).map((p) => ['prompts', p, 'reference'])
      : kind === 'agents'
        ? [
            ['prompt', 'reference'],
            ['sourceMemoryPrompt', 'reference'],
          ]
        : kind === 'bindings'
          ? [['recipe', 'candidateSelection', 'prompt']]
          : [];
  return paths
    .filter((path) => {
      const ref = at(body, path);
      if (!object(ref)) return false;
      const prompt = catalog.configs.prompts?.find((p) => p.id === ref.id && p.revision === ref.revision);
      if (object(prompt?.variants))
        return (
          !catalog.promptLanguageVariants ||
          !Object.keys(prompt.variants).some((tag) => tag.toLowerCase() === String(ref.language ?? '').toLowerCase())
        );
      return ref.language !== undefined;
    })
    .map((path) => [...path, 'language']);
}
