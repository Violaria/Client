import { type DriverManifest, type ModelParameterCatalog } from '@armillary/protocol';
import { at, object } from './editor.ts';
import type { Data, Kind, Path } from './editor.ts';
import type { Catalog, Schema } from './schema.ts';
import type { Translate } from '../../l10n.ts';

const profileNames: Record<
  string,
  'profileAgent' | 'profileCandidates' | 'profileNativeTools' | 'profileMedia' | 'profileBackground'
> = {
  agent: 'profileAgent',
  candidates: 'profileCandidates',
  nativeTools: 'profileNativeTools',
  media: 'profileMedia',
  background: 'profileBackground',
};
/** The execution profiles a driver can implement. */
export const knownProfiles = Object.keys(profileNames);
/** The readable name of a driver execution profile; an unknown profile shows its identifier. */
export function profileName(t: Translate, profile: string): string {
  const key = profileNames[profile];
  return key ? t(key) : profile;
}

/** Resolve the explicit instance revision; never infer the API from a model name. */
export function modelDriver(kind: Kind, body: Data, catalog: Catalog): DriverManifest | undefined {
  let id = body.driver;
  if (kind === 'bindings' && object(body.instance)) {
    const ref = body.instance;
    id = catalog.configs.instances.find((i) => i.id === ref.id && i.revision === ref.revision)?.driver;
  } else if (kind !== 'instances') return undefined;
  if (typeof id !== 'string') return undefined;
  return catalog.drivers.find((driver) => driver.id === id);
}
export function layerPath(kind: Kind): Path | undefined {
  return kind === 'bindings' ? ['recipe'] : kind === 'instances' ? ['modelDefaults'] : undefined;
}
export function aliasCatalog(kind: Kind, body: Data, catalog: Catalog): ModelParameterCatalog | undefined {
  const path = layerPath(kind),
    layer = path ? at(body, path) : undefined,
    parameters = modelDriver(kind, body, catalog)?.modelRecipes?.catalog;
  // Aliases saved against another catalog stay as written; editing them records the current catalog.
  return parameters && object(layer) && (layer.catalogRevision ?? parameters.revision) === parameters.revision
    ? parameters
    : undefined;
}
/** The edit that records the current parameter catalog, when an edit at `path` changes aliases written against another. */
export function catalogPin(
  kind: Kind,
  body: Data,
  catalog: Catalog,
  path: Path,
): { path: Path; value: ModelParameterCatalog['revision'] } | undefined {
  const layer = layerPath(kind);
  if (!layer || path.length < 2 || path[0] !== layer[0] || path[1] !== 'aliases') return undefined;
  const parameters = modelDriver(kind, body, catalog)?.modelRecipes?.catalog;
  const current = at(body, layer);
  if (!parameters || (object(current) && current.catalogRevision === parameters.revision)) return undefined;
  return { path: [...layer, 'catalogRevision'], value: parameters.revision };
}
/** Catalog ranges and enums are suggestions, not a native API whitelist. */
export function aliasSchema(rule: unknown): Schema {
  if (!object(rule)) return {};
  let schema: Data;
  switch (rule.kind) {
    case 'number':
      schema = { type: rule.integer === true ? 'integer' : 'number' };
      break;
    case 'boolean':
      schema = { type: 'boolean' };
      break;
    case 'enum':
    case 'text':
      schema = { type: 'string' };
      break;
    case 'list':
    case 'set':
      schema = { type: 'array', items: { type: 'string' } };
      break;
    case 'ints':
      schema = { type: 'array', items: { type: 'integer' } };
      break;
    case 'bias':
      schema = { type: 'object', additionalProperties: { type: 'number' } };
      break;
    default:
      return {};
  }
  if (Object.hasOwn(rule, 'initial')) schema.default = structuredClone(rule.initial);
  return schema;
}
export function modelSchema(kind: Kind, body: Data, catalog: Catalog, path: Path): Schema | undefined {
  const layer = layerPath(kind);
  if (layer && path.length === 2 && path[0] === layer[0] && path[1] === 'aliases') {
    const rules = aliasCatalog(kind, body, catalog)?.parameters;
    return {
      type: 'object',
      properties: rules ? Object.fromEntries(Object.entries(rules).map(([key, rule]) => [key, aliasSchema(rule)])) : {},
      additionalProperties: {},
    };
  }
  // Native JSON is independent of the alias form catalog, including future keys.
  if (
    modelDriver(kind, body, catalog)?.modelRecipes &&
    ((kind === 'bindings' && path.length === 1 && path[0] === 'parameters') ||
      (kind === 'instances' && path.length === 2 && path[0] === 'modelDefaults' && path[1] === 'parameters'))
  )
    return {};
  return undefined;
}
export function aliasRule(kind: Kind, body: Data, catalog: Catalog, path: Path): unknown {
  const layer = layerPath(kind);
  return layer && path.length === 3 && path[0] === layer[0] && path[1] === 'aliases' && typeof path[2] === 'string'
    ? aliasCatalog(kind, body, catalog)?.parameters[path[2]]
    : undefined;
}
