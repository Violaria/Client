import { ProtocolHeaders } from '@armillary/protocol';
import type { ConfigDeletion, DriverCatalog, DriverManifest } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { supports } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
import { configTypes } from '../../configSchemas.ts';
import { equal, object, type Data, type Kind } from '../configuration/editor.ts';
import { newest } from '../configuration/schema.ts';
import { RETRIEVAL, knowledgeLimits } from '../configuration/knowledge.ts';
import { naturalOrder } from '../configuration/roster.ts';
import { listAll } from '../gateway/routing.ts';
import { operationId, publication, send } from '../gateway/client.ts';
import { granted, withGrants, type Ref } from './grants.ts';

/** What the Host has of knowledge bases: newest revisions only. */
export interface Knowledge {
  /** Drivers of services that answer searches. */
  drivers: DriverManifest[];
  services: Data[];
  bases: Data[];
  families: Data[];
  /** Bindings of the models an index of notes may use. */
  embeddings: Data[];
  rerankers: Data[];
  /** The retrieval capability, absent until a Host first serves one. */
  capability?: Data;
  /** Instances the gateway has a policy for; only these can be tested. */
  policies: Set<string>;
  /** The newest revision of every backend instance, whose names a new service may not repeat for the same driver. */
  instances: Data[];
  /** The IDs of every binding, which a new one may not take. */
  bindingIds: Set<string>;
}
export const instanceOf = (base: Data): string => (object(base.Instance) ? String(base.Instance.Id) : '');
export const refOf = (item: Data): Ref => ({ Id: String(item.Id) });
/** The exact revision of a configuration, as an operation on that revision names it. */
export const exactOf = (item: Data) => ({ Id: String(item.Id), Revision: Number(item.Revision) });
export const basesOf = (knowledge: Knowledge, service: string) =>
  knowledge.bases.filter((base) => instanceOf(base) === service);
/** The recipes that may search a base. */
export const grantedTo = (knowledge: Knowledge, base: string) =>
  new Set(knowledge.families.flatMap((family) => granted(family, base)));

const listed = async (api: Api, kind: Kind) => {
  const items = await api.request(route('ListConfig', { Kind: kind }));
  if (!Array.isArray(items)) throw new Failure('Protocol.Invalid', 'Invalid configuration list');
  items.forEach((item) => validate(configTypes[kind], item));
  return newest(items as Data[]).sort((a, b) => naturalOrder(String(a.Id), String(b.Id)));
};

const bindingsOf = (bindings: Data[], capability: string) =>
  bindings.filter((binding) => object(binding.Capability) && binding.Capability.Id === capability);

export async function loadKnowledge(api: Api): Promise<Knowledge> {
  const [catalog, instances, bindings, capabilities, families, policies] = await Promise.all([
    api.request(route('ListDrivers')),
    listed(api, 'Instances'),
    listed(api, 'CapabilityBindings'),
    listed(api, 'Capabilities'),
    supports(api, 'NamedRecipeBranches') ? listed(api, 'RecipeFamilies') : [],
    listAll(api, 'InstancePolicies'),
  ]);
  validate('DriverCatalog', catalog);
  const drivers = (catalog as DriverCatalog).Items.filter((driver) => driver.Capabilities.includes(RETRIEVAL));
  const serving = new Set(drivers.map((driver) => driver.Id));
  return {
    drivers,
    services: instances.filter((instance) => serving.has(String(instance.Driver))),
    bases: bindingsOf(bindings, RETRIEVAL),
    families,
    embeddings: bindingsOf(bindings, 'Text.Embedding'),
    rerankers: bindingsOf(bindings, 'Text.Rerank'),
    capability: capabilities.find((capability) => capability.Id === RETRIEVAL),
    policies: new Set(policies.flatMap((policy) => (object(policy.Instance) ? [String(policy.Instance.Id)] : []))),
    instances,
    bindingIds: new Set(bindings.map((binding) => String(binding.Id))),
  };
}

/** Publishes `body` as the revision after the newest one, and returns it. */
async function publish(api: Api, kind: Kind, body: Data, current?: Data): Promise<Data> {
  const expected = Number(current?.Revision ?? 0);
  const next = { ...body, Revision: expected + 1 };
  const result = await api.request(route('PublishConfig', { Kind: kind }), next, {
    [ProtocolHeaders.IfMatch]: String(expected),
  });
  validate(configTypes[kind], result);
  return next;
}
async function remove(api: Api, kind: Kind, item: Data) {
  const id = String(item.Id);
  const revision = Number(item.Revision);
  const result = await api.request(route('DeleteConfig', { Kind: kind, ConfigId: id }), undefined, {
    [ProtocolHeaders.IfMatch]: String(revision),
  });
  validate('ConfigDeletion', result);
  const deletion = result as ConfigDeletion;
  if (deletion.Kind !== kind || deletion.Id !== id || deletion.Revision !== revision)
    throw new Failure('Protocol.Identity', 'Deletion belongs to another configuration');
}

/** Publishes the families whose recipes a change of grants changes. */
async function publishGrants(api: Api, knowledge: Knowledge, grants: { base: Ref; wanted: ReadonlySet<string> }[]) {
  const bases = new Set([...knowledge.bases.map((base) => String(base.Id)), ...grants.map(({ base }) => base.Id)]);
  for (const family of knowledge.families) {
    const next = grants.reduce((value, { base, wanted }) => withGrants(value, base, wanted, bases), family);
    if (!equal(next, family)) await publish(api, 'RecipeFamilies', next, family);
  }
}

const text = { type: 'string', maxLength: 1024 };
const closed = (properties: Data, required: string[]) => ({
  type: 'object',
  properties,
  required,
  additionalProperties: false,
});
/** The retrieval capability, as the first service of a Host publishes it. */
const capability: Data = {
  Id: RETRIEVAL,
  Version: '1.0.0',
  Streaming: false,
  SideEffect: 'None',
  InputSchema: closed(
    {
      Query: { type: 'string', minLength: 1, maxLength: 8192 },
      Limit: { type: 'integer', minimum: 1, maximum: 50 },
    },
    ['Query'],
  ),
  OutputSchema: closed(
    {
      Passages: {
        type: 'array',
        maxItems: 50,
        items: closed(
          {
            Text: { type: 'string', minLength: 1 },
            Truncated: { type: 'boolean' },
            Title: text,
            Location: text,
            Url: text,
            Score: { type: 'number' },
          },
          ['Text'],
        ),
      },
    },
    ['Passages'],
  ),
  ParametersSchema: { type: 'object' },
};

/** Adds a service and lets the gateway call it. */
export async function addService(
  api: Api,
  knowledge: Knowledge,
  service: { id: string; displayName: string; driver: string; endpoint: string },
) {
  if (!knowledge.capability) await publish(api, 'Capabilities', capability);
  const saved = await publish(api, 'Instances', {
    Id: service.id,
    DisplayName: service.displayName,
    Driver: service.driver,
    Endpoint: service.endpoint,
    ResourceGroup: service.id,
    MaxConcurrency: 4,
    Parameters: {},
  });
  if (knowledge.policies.has(service.id)) return saved;
  const policy = {
    Id: service.id,
    Revision: 1,
    Instance: refOf(saved),
    Enabled: true,
    Probe: { Enabled: true, IntervalSeconds: 3600 },
  };
  await send(api, publication('InstancePolicies', policy, 0, operationId()));
  return saved;
}
/** Saves a service; its bases name it by ID and use the new settings. */
export async function saveService(api: Api, knowledge: Knowledge, body: Data) {
  const current = knowledge.services.find((service) => service.Id === body.Id);
  await publish(api, 'Instances', body, current);
}
export const deleteService = (api: Api, service: Data) => remove(api, 'Instances', service);

/** Saves a base and the recipes that may search it. */
export async function saveBase(
  api: Api,
  knowledge: Knowledge,
  base: { id: string; service: string; parameters: Data },
) {
  const current = knowledge.bases.find((item) => item.Id === base.id);
  const service = knowledge.services.find((item) => item.Id === base.service);
  if (!service || !knowledge.capability) throw new Failure('Config.Missing', 'The service is no longer listed', true);
  const body: Data = {
    ...knowledgeLimits,
    ...current,
    Id: base.id,
    Capability: refOf(knowledge.capability),
    Instance: refOf(service),
    Parameters: base.parameters,
  };
  const saved =
    current && equal({ ...body, Revision: current.Revision }, current)
      ? current
      : await publish(api, 'CapabilityBindings', body, current);
  await publishGrants(api, knowledge, [{ base: refOf(saved), wanted: grantedTo(knowledge, base.id) }]);
}
/** Deletes a base after the recipes that search it have given it up. */
export async function deleteBase(api: Api, knowledge: Knowledge, base: Data) {
  await publishGrants(api, knowledge, [{ base: refOf(base), wanted: new Set() }]);
  await remove(api, 'CapabilityBindings', base);
}

/** A collection of documents a service has: a dataset, or a wiki's namespace. */
export interface Collection {
  id: string | number;
  name: string;
  documents?: number;
}
export function collections(probe: unknown): Collection[] {
  const observation = object(probe) ? probe.Observation : undefined;
  const items = object(observation) && Array.isArray(observation.Collections) ? observation.Collections : [];
  return items.filter(object).map((item) => ({
    id: typeof item.Id === 'number' ? item.Id : String(item.Id),
    name: String(item.Name ?? ''),
    ...(typeof item.Documents === 'number' ? { documents: item.Documents } : {}),
  }));
}
/** The index the Host keeps of a base of notes. */
export interface NoteIndex {
  base: string;
  /** Notes in the index, once it answers searches. */
  notes?: number;
  passages: number;
  /** Passages not in the index yet. */
  waiting: number;
  error?: string;
}
export function noteIndexes(probe: unknown): NoteIndex[] {
  const observation = object(probe) ? probe.Observation : undefined;
  const items = object(observation) && Array.isArray(observation.Indexes) ? observation.Indexes : [];
  return items.filter(object).map((item) => ({
    base: String(item.Base),
    passages: Number(item.Passages),
    waiting: Number(item.Waiting),
    ...(typeof item.Notes === 'number' ? { notes: item.Notes } : {}),
    ...(typeof item.Error === 'string' ? { error: item.Error } : {}),
  }));
}
/** The `file:` address of a folder, and the folder of such an address. */
export const addressOf = (folder: string) =>
  `file:///${folder.replace(/^\/+/, '').split('/').map(encodeURIComponent).join('/')}`;
export function folderOf(address: string): string {
  try {
    return decodeURIComponent(new URL(address).pathname);
  } catch {
    return '';
  }
}
export const isFolder = (path: string) => /^\/[^/]/.test(path) && !path.split('/').includes('..');
