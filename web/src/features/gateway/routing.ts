import { services, inferenceServices } from '../configuration/services.ts';
import { ProtocolHeaders } from '@armillary/protocol';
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
type Reference = { Id: string; Revision: number };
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
  const saved = await api.request(path('ListConfig', { Kind: kind }));
  const newest = new Map<string, Data>();
  for (const item of Array.isArray(saved) ? saved : [])
    if (object(item) && Number(item.Revision) > Number(newest.get(String(item.Id))?.Revision ?? 0))
      newest.set(String(item.Id), item);
  return [...newest.values()];
}

/** The value with every naming of route `from` moved to `to`: a recipe's route, its switchable routes and consumers. */
function renameRoute(value: unknown, from: string, to: Reference, key = ''): unknown {
  if (Array.isArray(value))
    return value.map((item) => (key === 'Routes' && item === from ? to.Id : renameRoute(item, from, to)));
  if (!object(value)) return value;
  if ((key === 'ModelRoute' || key === 'Route') && value.Id === from && Object.keys(value).length === 1)
    return { Id: to.Id };
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, renameRoute(v, from, to, k)]));
}
type Balance = import('@armillary/protocol').GatewayBudgetBalance;
export function monthlyBudgets(groups: Data[], balances: Balance[]) {
  return groups.flatMap((group) =>
    (Array.isArray(group.Limits) ? group.Limits : [])
      .filter(
        (limit) =>
          object(limit) &&
          limit.Calendar === 'Month' &&
          limit.Metric === 'Cost' &&
          limit.Unit === 'Currency' &&
          limit.Currency,
      )
      .map((limit) => ({
        group: String(group.Id),
        id: String(limit.Id),
        zone: String(limit.TimeZone),
        currency: String(limit.Currency),
        balance: balances.find((row) => row.Group === group.Id && row.LimitId === limit.Id),
      })),
  );
}
/** The newest revision of every configuration of a gateway kind, following the pages to their end. */
export async function listAll(api: Api, kind: Kind, balances?: Balance[]): Promise<Data[]> {
  const items: Data[] = [];
  let after: string | undefined;
  do {
    const page = await send<Page>(api, list(kind, after));
    balances?.push(...(page.Budgets ?? []));
    items.push(...page.Items.map((item) => item.Value as unknown as Data));
    after = page.NextId;
  } while (after);
  // The list holds every saved revision; a form edits the newest.
  const newest = new Map<unknown, Data>();
  for (const item of items) {
    const top = newest.get(item.Id);
    if (!top || Number(item.Revision) > Number(top.Revision)) newest.set(item.Id, item);
  }
  return [...newest.values()];
}

export function routing(api: Api): Routing {
  const all = (kind: 'Routes' | 'Policies' | 'InstancePolicies') => listAll(api, kind);
  // A route deleted earlier continues its revisions.
  async function lastRevision(id: string) {
    let revision = 0;
    for (;;) {
      try {
        await send(api, {
          operation: 'Configurations/Read',
          input: { Kind: 'Routes', Reference: { Id: id, Revision: revision + 1 } },
        });
        revision++;
      } catch (error) {
        if (error instanceof Failure && error.code === 'Gateway.ConfigMissing') return revision;
        throw error;
      }
    }
  }
  const serves = (route: Data, binding: Reference) =>
    Array.isArray(route.Candidates) &&
    route.Candidates.length === 1 &&
    object(route.Candidates[0]) &&
    object(route.Candidates[0].Target) &&
    object(route.Candidates[0].Target.Reference) &&
    route.Candidates[0].Target.Reference.Id === binding.Id;
  return {
    lastRevision,
    async unrouted() {
      const [saved, routes, policies] = await Promise.all([
        api.request(path('ListConfig', { Kind: 'Bindings' })),
        all('Routes'),
        all('Policies'),
      ]);
      const newest = new Map<string, Data>();
      for (const item of Array.isArray(saved) ? saved : [])
        if (object(item) && Number(item.Revision) > Number(newest.get(String(item.Id))?.Revision ?? 0))
          newest.set(String(item.Id), item);
      const off = routes.filter((route) => route.Enabled === false);
      const served = new Set(
        routes.flatMap((route) =>
          (Array.isArray(route.Candidates) ? route.Candidates : []).flatMap((candidate) =>
            object(candidate) && object(candidate.Target) && object(candidate.Target.Reference)
              ? [String(candidate.Target.Reference.Id)]
              : [],
          ),
        ),
      );
      const [policy] = [...policies].sort((a, b) => naturalOrder(String(a.Id), String(b.Id)));
      const waiting = [...newest.values()]
        .filter(
          (binding) =>
            Array.isArray(binding.Capabilities) &&
            binding.Capabilities.includes('Chat') &&
            !served.has(String(binding.Id)),
        )
        .sort((a, b) => naturalOrder(String(a.Id), String(b.Id)));
      const firstBinding = (route: Data) => {
        const candidate = Array.isArray(route.Candidates) ? route.Candidates[0] : undefined;
        const id =
          object(candidate) && object(candidate.Target) && object(candidate.Target.Reference)
            ? candidate.Target.Reference.Id
            : undefined;
        return newest.get(String(id)) ?? { Id: id };
      };
      const disabled: Unrouted[] = off.map((route) => ({
        binding: firstBinding(route),
        route,
        expected: Number(route.Revision),
        saved: true,
      }));
      const drafts = await Promise.all(
        waiting.map(async (binding) => {
          const expected = await lastRevision(String(binding.Id));
          const reference = { Id: String(binding.Id) };
          return {
            binding,
            expected,
            saved: false,
            route: {
              Id: reference.Id,
              Revision: expected + 1,
              Enabled: false,
              Aliases: [],
              Strategy: 'Priority',
              Policy: { Id: policy ? String(policy.Id) : '' },
              Requirements: { Capabilities: ['Chat'], Profiles: ['Agent'], ContinuationFormats: [] },
              Candidates: [
                { Id: reference.Id, Target: { Kind: 'Model', Reference: reference }, Priority: 0, Weight: 1 },
              ],
            },
          };
        }),
      );
      return [...disabled, ...drafts].sort((a, b) => naturalOrder(String(a.route.Id), String(b.route.Id)));
    },
    async remove(binding) {
      const route = (await all('Routes')).find((item) => item.Id === binding.Id && serves(item, binding));
      if (!route) return undefined;
      await api.request(path('DeleteConfig', { Kind: 'Routes', ConfigId: binding.Id }), undefined, {
        [ProtocolHeaders.IfMatch]: String(route.Revision),
      });
      return route;
    },
    async restore(route) {
      const revision = Number(route.Revision);
      await send(api, publication('Routes', { ...route, Revision: revision + 1 }, revision, operationId()));
    },
    async rename(route, name) {
      const from = String(route.Id);
      if (!ROUTE_NAME.test(name)) throw new Failure('Config.Input', 'Invalid route name');
      if ((await all('Routes')).some((item) => item.Id === name))
        throw new Failure('Config.Conflict', 'A route of this name exists');
      const expected = await lastRevision(name);
      const renamed = { ...route, Id: name, Revision: expected + 1 };
      await send(api, publication('Routes', renamed, expected, operationId()));
      const to = { Id: name, Revision: expected + 1 };
      // Recipe families and standalone recipes. A family's members (`Family` and `Family@Branch`) are published
      // through their family.
      const families = await newestConfigs(api, 'RecipeFamilies');
      const member = (id: string) =>
        families.some((family) => id === family.Id || id.startsWith(`${String(family.Id)}@`));
      const recipes = (await newestConfigs(api, 'Recipes')).filter((recipe) => !member(String(recipe.Id)));
      for (const [kind, items] of [
        ['RecipeFamilies', families],
        ['Recipes', recipes],
      ] as const)
        for (const item of items) {
          const moved = renameRoute(item, from, to) as Data;
          if (JSON.stringify(moved) === JSON.stringify(item)) continue;
          const revision = Number(item.Revision);
          await api.request(
            path('PublishConfig', { Kind: kind }),
            { ...moved, Revision: revision + 1 },
            {
              [ProtocolHeaders.IfMatch]: String(revision),
            },
          );
        }
      for (const consumer of await listAll(api, 'Consumers')) {
        const moved = renameRoute(consumer, from, to) as Data;
        if (JSON.stringify(moved) === JSON.stringify(consumer)) continue;
        const revision = Number(consumer.Revision);
        await send(api, publication('Consumers', { ...moved, Revision: revision + 1 }, revision, operationId()));
      }
      await api.request(path('DeleteConfig', { Kind: 'Routes', ConfigId: from }), undefined, {
        [ProtocolHeaders.IfMatch]: String(route.Revision),
      });
      return renamed;
    },
  };
}

/** What the gateway forms pick from: instances, bindings, routes and policies. */
export async function gatewayCatalog(api: Api): Promise<Catalog> {
  const [directory, bindings, routes, policies] = await Promise.all([
    services(api),
    api.request(path('ListConfig', { Kind: 'Bindings' })),
    listAll(api, 'Routes'),
    listAll(api, 'Policies'),
  ]);
  return {
    configs: {
      Instances: inferenceServices(directory) as Data[],
      Bindings: Array.isArray(bindings) ? bindings : [],
    } as Catalog['configs'],
    drivers: [],
    routes,
    policies,
  };
}
