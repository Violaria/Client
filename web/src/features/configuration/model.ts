import { type DriverManifest, type ModelParameterCatalog } from '@armillary/protocol';
import { at, object } from './editor.ts';
import type { Data, Kind, Path } from './editor.ts';
import type { Catalog, Schema } from './schema.ts';
import type { Translate } from '../../l10n.ts';

const profileNames: Record<
  string,
  'profileAgent' | 'profileCandidates' | 'profileNativeTools' | 'profileMedia' | 'profileBackground'
> = {
  Agent: 'profileAgent',
  Candidates: 'profileCandidates',
  NativeTools: 'profileNativeTools',
  Media: 'profileMedia',
  Background: 'profileBackground',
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
  let id = body.Driver;
  if (kind === 'Bindings' && object(body.Instance)) {
    const ref = body.Instance;
    id = catalog.configs.Instances.find((i) => i.Id === ref.Id && i.Revision === ref.Revision)?.Driver;
  } else if (kind !== 'Instances') return undefined;
  if (typeof id !== 'string') return undefined;
  return catalog.drivers.find((driver) => driver.Id === id);
}
export function layerPath(kind: Kind): Path | undefined {
  return kind === 'Bindings' ? ['Recipe'] : kind === 'Instances' ? ['ModelDefaults'] : undefined;
}
export function aliasCatalog(kind: Kind, body: Data, catalog: Catalog): ModelParameterCatalog | undefined {
  const path = layerPath(kind),
    layer = path ? at(body, path) : undefined,
    parameters = modelDriver(kind, body, catalog)?.ModelRecipes?.Catalog;
  // Aliases saved against another catalog stay as written; editing them records the current catalog.
  return parameters && object(layer) && (layer.CatalogRevision ?? parameters.Revision) === parameters.Revision
    ? parameters
    : undefined;
}
/** The edit that records the current parameter catalog, when an edit at `path` changes aliases written against another. */
export function catalogPin(
  kind: Kind,
  body: Data,
  catalog: Catalog,
  path: Path,
): { path: Path; value: ModelParameterCatalog['Revision'] } | undefined {
  const layer = layerPath(kind);
  if (!layer || path.length < 2 || path[0] !== layer[0] || path[1] !== 'Aliases') return undefined;
  const parameters = modelDriver(kind, body, catalog)?.ModelRecipes?.Catalog;
  const current = at(body, layer);
  if (!parameters || (object(current) && current.CatalogRevision === parameters.Revision)) return undefined;
  return { path: [...layer, 'CatalogRevision'], value: parameters.Revision };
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
  if (layer && path.length === 2 && path[0] === layer[0] && path[1] === 'Aliases') {
    const rules = aliasCatalog(kind, body, catalog)?.Parameters;
    return {
      type: 'object',
      properties: rules ? Object.fromEntries(Object.entries(rules).map(([key, rule]) => [key, aliasSchema(rule)])) : {},
      additionalProperties: {},
    };
  }
  // Native JSON is independent of the alias form catalog, including future keys.
  if (
    modelDriver(kind, body, catalog)?.ModelRecipes &&
    ((kind === 'Bindings' && path.length === 1 && path[0] === 'Parameters') ||
      (kind === 'Instances' && path.length === 2 && path[0] === 'ModelDefaults' && path[1] === 'Parameters'))
  )
    return {};
  return undefined;
}
export function aliasRule(kind: Kind, body: Data, catalog: Catalog, path: Path): unknown {
  const layer = layerPath(kind);
  return layer && path.length === 3 && path[0] === layer[0] && path[1] === 'Aliases' && typeof path[2] === 'string'
    ? aliasCatalog(kind, body, catalog)?.Parameters[path[2]]
    : undefined;
}
