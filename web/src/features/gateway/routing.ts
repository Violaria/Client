import { HEADERS } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Failure } from '../../protocol.ts';
import { route as path } from '../../routes.ts';
import { object, type Data } from '../configuration/editor.ts';
import { naturalOrder } from '../configuration/roster.ts';
import type { Catalog } from '../configuration/schema.ts';
import { list, operationId, publication, send, type Kind, type Page } from './client.ts';

/** A conversation binding that no route serves, with the route that would list it on the Models page. */
export interface Unrouted {
  binding: Data;
  route: Data;
  expected: number;
  /** The route is saved and switched off; otherwise it is a draft for a model no route serves. */
  saved: boolean;
}
type Reference = { id: string; revision: number };
/** The route that lists a connected conversation model on the Models page, under the binding's name. */
export interface Routing {
  /** Routes switched off, and conversation bindings no route serves, each with a route switched off. */
  unrouted: () => Promise<Unrouted[]>;
  /** Deletes the route that serves only `binding`, returning it to publish again. */
  remove: (binding: Reference) => Promise<Data | undefined>;
  restore: (route: Data) => Promise<void>;
  /**
   * Gives a route a new name: publishes it under the name, moves the recipe families, recipes and consumers that name
   * it, and deletes the old route. Returns the renamed route.
   */
  rename: (route: Data, name: string) => Promise<Data>;
  /** The last revision a route name has had, 0 for a name never used. */
  lastRevision: (id: string) => Promise<number>;
}
/** A route name the gateway accepts. */
export const ROUTE_NAME = /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/;

/** The newest revision of every saved configuration of a kind. */
export async function newestConfigs(api: Api, kind: string): Promise<Data[]> {
  const saved = await api.request(path('listConfig', { kind }));
  const newest = new Map<string, Data>();
  for (const item of Array.isArray(saved) ? saved : [])
    if (object(item) && Number(item.revision) > Number(newest.get(String(item.id))?.revision ?? 0))
      newest.set(String(item.id), item);
  return [...newest.values()];
}

/** The value with every naming of route `from` moved to `to`: a recipe's route, its switchable routes and consumers. */
function renameRoute(value: unknown, from: string, to: Reference, key = ''): unknown {
  if (Array.isArray(value))
    return value.map((item) => (key === 'routes' && item === from ? to.id : renameRoute(item, from, to)));
  if (!object(value)) return value;
  if ((key === 'modelRoute' || key === 'route') && value.id === from && 'revision' in value) return { ...to };
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, renameRoute(v, from, to, k)]));
}
/** The newest revision of every configuration of a gateway kind, following the pages to their end. */
export async function listAll(api: Api, kind: Kind): Promise<Data[]> {
  const items: Data[] = [];
  let after: string | undefined;
  do {
    const page = await send<Page>(api, list(kind, after));
    items.push(...page.items.map((item) => item.value as unknown as Data));
    after = page.nextId;
  } while (after);
  // The list holds every saved revision; a form edits the newest.
  const newest = new Map<unknown, Data>();
  for (const item of items) {
    const top = newest.get(item.id);
    if (!top || Number(item.revision) > Number(top.revision)) newest.set(item.id, item);
  }
  return [...newest.values()];
}

export function routing(api: Api): Routing {
  const all = (kind: 'routes' | 'policies' | 'instancePolicies') => listAll(api, kind);
  // A route deleted earlier continues its revisions.
  async function lastRevision(id: string) {
    let revision = 0;
    for (;;) {
      try {
        await send(api, {
          operation: 'configurations/read',
          input: { kind: 'routes', reference: { id, revision: revision + 1 } },
        });
        revision++;
      } catch (error) {
        if (error instanceof Failure && error.code === 'gateway.configMissing') return revision;
        throw error;
      }
    }
  }
  const serves = (route: Data, binding: Reference) =>
    Array.isArray(route.candidates) &&
    route.candidates.length === 1 &&
    object(route.candidates[0]) &&
    object(route.candidates[0].target) &&
    object(route.candidates[0].target.reference) &&
    route.candidates[0].target.reference.id === binding.id;
  return {
    lastRevision,
    async unrouted() {
      const [saved, routes, policies, instancePolicies] = await Promise.all([
        api.request(path('listConfig', { kind: 'bindings' })),
        all('routes'),
        all('policies'),
        all('instancePolicies'),
      ]);
      const newest = new Map<string, Data>();
      for (const item of Array.isArray(saved) ? saved : [])
        if (object(item) && Number(item.revision) > Number(newest.get(String(item.id))?.revision ?? 0))
          newest.set(String(item.id), item);
      const off = routes.filter((route) => route.enabled === false);
      const served = new Set(
        routes.flatMap((route) =>
          (Array.isArray(route.candidates) ? route.candidates : []).flatMap((candidate) =>
            object(candidate) && object(candidate.target) && object(candidate.target.reference)
              ? [String(candidate.target.reference.id)]
              : [],
          ),
        ),
      );
      const ordered = [...policies].sort((a, b) => naturalOrder(String(a.id), String(b.id)));
      const waiting = [...newest.values()]
        .filter(
          (binding) =>
            Array.isArray(binding.capabilities) &&
            binding.capabilities.includes('chat') &&
            !served.has(String(binding.id)),
        )
        .sort((a, b) => naturalOrder(String(a.id), String(b.id)));
      const firstBinding = (route: Data) => {
        const candidate = Array.isArray(route.candidates) ? route.candidates[0] : undefined;
        const id =
          object(candidate) && object(candidate.target) && object(candidate.target.reference)
            ? candidate.target.reference.id
            : undefined;
        return newest.get(String(id)) ?? { id };
      };
      const disabled: Unrouted[] = off.map((route) => ({
        binding: firstBinding(route),
        route,
        expected: Number(route.revision),
        saved: true,
      }));
      const drafts = await Promise.all(
        waiting.map(async (binding) => {
          const instance = object(binding.instance) ? binding.instance.id : undefined;
          const own = instancePolicies.find((item) => object(item.instance) && item.instance.id === instance);
          const locality = typeof own?.locality === 'string' ? own.locality : 'local';
          const policy = ordered.find((item) => item.maximumLocality === locality) ?? ordered[0];
          const expected = await lastRevision(String(binding.id));
          const reference = { id: String(binding.id), revision: Number(binding.revision) };
          return {
            binding,
            expected,
            saved: false,
            route: {
              id: reference.id,
              revision: expected + 1,
              enabled: false,
              aliases: [],
              strategy: 'priority',
              policy: policy ? { id: policy.id, revision: policy.revision } : { id: '', revision: 1 },
              requirements: { capabilities: ['chat'], profiles: ['agent'], continuationFormats: [] },
              candidates: [{ id: reference.id, target: { kind: 'model', reference }, priority: 0, weight: 1 }],
            },
          };
        }),
      );
      return [...disabled, ...drafts].sort((a, b) => naturalOrder(String(a.route.id), String(b.route.id)));
    },
    async remove(binding) {
      const route = (await all('routes')).find((item) => item.id === binding.id && serves(item, binding));
      if (!route) return undefined;
      await api.request(path('deleteConfig', { kind: 'routes', configId: binding.id }), undefined, {
        [HEADERS.ifMatch]: String(route.revision),
      });
      return route;
    },
    async restore(route) {
      const revision = Number(route.revision);
      await send(api, publication('routes', { ...route, revision: revision + 1 }, revision, operationId()));
    },
    async rename(route, name) {
      const from = String(route.id);
      if (!ROUTE_NAME.test(name)) throw new Failure('config.input', 'Invalid route name');
      if ((await all('routes')).some((item) => item.id === name))
        throw new Failure('config.conflict', 'A route of this name exists');
      const expected = await lastRevision(name);
      const renamed = { ...route, id: name, revision: expected + 1 };
      await send(api, publication('routes', renamed, expected, operationId()));
      const to = { id: name, revision: expected + 1 };
      // Recipe families and standalone recipes. A family's members (`Family` and `Family@Branch`) are published
      // through their family.
      const families = await newestConfigs(api, 'recipeFamilies');
      const member = (id: string) =>
        families.some((family) => id === family.id || id.startsWith(`${String(family.id)}@`));
      const recipes = (await newestConfigs(api, 'recipes')).filter((recipe) => !member(String(recipe.id)));
      for (const [kind, items] of [
        ['recipeFamilies', families],
        ['recipes', recipes],
      ] as const)
        for (const item of items) {
          const moved = renameRoute(item, from, to) as Data;
          if (JSON.stringify(moved) === JSON.stringify(item)) continue;
          const revision = Number(item.revision);
          await api.request(
            path('publishConfig', { kind }),
            { ...moved, revision: revision + 1 },
            {
              [HEADERS.ifMatch]: String(revision),
            },
          );
        }
      for (const consumer of await listAll(api, 'consumers')) {
        const moved = renameRoute(consumer, from, to) as Data;
        if (JSON.stringify(moved) === JSON.stringify(consumer)) continue;
        const revision = Number(consumer.revision);
        await send(api, publication('consumers', { ...moved, revision: revision + 1 }, revision, operationId()));
      }
      await api.request(path('deleteConfig', { kind: 'routes', configId: from }), undefined, {
        [HEADERS.ifMatch]: String(route.revision),
      });
      return renamed;
    },
  };
}

/** What the gateway forms pick from: instances, bindings, routes and policies. */
export async function gatewayCatalog(api: Api): Promise<Catalog> {
  const [instances, bindings, routes, policies] = await Promise.all([
    api.request(path('listConfig', { kind: 'instances' })),
    api.request(path('listConfig', { kind: 'bindings' })),
    listAll(api, 'routes'),
    listAll(api, 'policies'),
  ]);
  return {
    configs: {
      instances: Array.isArray(instances) ? instances : [],
      bindings: Array.isArray(bindings) ? bindings : [],
    } as Catalog['configs'],
    drivers: [],
    routes,
    policies,
  };
}
