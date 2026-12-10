import { HEADERS } from '@armillary/protocol';
import type { ConfigDeletion, DriverCatalog, DriverManifest } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { supports } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
import { configTypes } from '../../configSchemas.ts';
import { equal, object, type Data, type Kind } from '../configuration/editor.ts';
import { newest } from '../configuration/Fields.tsx';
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
  /** The IDs of every backend instance and every binding, which a new one may not take. */
  instanceIds: Set<string>;
  bindingIds: Set<string>;
}
export const instanceOf = (base: Data): string => (object(base.instance) ? String(base.instance.id) : '');
export const refOf = (item: Data): Ref => ({ id: String(item.id), revision: Number(item.revision) });
export const basesOf = (knowledge: Knowledge, service: string) =>
  knowledge.bases.filter((base) => instanceOf(base) === service);
/** The recipes that may search a base. */
export const grantedTo = (knowledge: Knowledge, base: string) =>
  new Set(knowledge.families.flatMap((family) => granted(family, base)));

const listed = async (api: Api, kind: Kind) => {
  const items = await api.request(route('listConfig', { kind }));
  if (!Array.isArray(items)) throw new Failure('protocol.invalid', 'Invalid configuration list');
  items.forEach((item) => validate(configTypes[kind], item));
  return newest(items as Data[]).sort((a, b) => naturalOrder(String(a.id), String(b.id)));
};

const bindingsOf = (bindings: Data[], capability: string) =>
  bindings.filter((binding) => object(binding.capability) && binding.capability.id === capability);

export async function loadKnowledge(api: Api): Promise<Knowledge> {
  const [catalog, instances, bindings, capabilities, families, policies] = await Promise.all([
    api.request(route('listDrivers')),
    listed(api, 'instances'),
    listed(api, 'capabilityBindings'),
    listed(api, 'capabilities'),
    supports(api, 'namedRecipeBranches') ? listed(api, 'recipeFamilies') : [],
    listAll(api, 'instancePolicies'),
  ]);
  validate('DriverCatalog', catalog);
  const drivers = (catalog as DriverCatalog).items.filter((driver) => driver.capabilities.includes(RETRIEVAL));
  const serving = new Set(drivers.map((driver) => driver.id));
  return {
    drivers,
    services: instances.filter((instance) => serving.has(String(instance.driver))),
    bases: bindingsOf(bindings, RETRIEVAL),
    families,
    embeddings: bindingsOf(bindings, 'text.embedding'),
    rerankers: bindingsOf(bindings, 'text.rerank'),
    capability: capabilities.find((capability) => capability.id === RETRIEVAL),
    policies: new Set(policies.flatMap((policy) => (object(policy.instance) ? [String(policy.instance.id)] : []))),
    instanceIds: new Set(instances.map((instance) => String(instance.id))),
    bindingIds: new Set(bindings.map((binding) => String(binding.id))),
  };
}

/** Publishes `body` as the revision after the newest one, and returns it. */
async function publish(api: Api, kind: Kind, body: Data, current?: Data): Promise<Data> {
  const expected = Number(current?.revision ?? 0);
  const next = { ...body, revision: expected + 1 };
  const result = await api.request(route('publishConfig', { kind }), next, { [HEADERS.ifMatch]: String(expected) });
  validate(configTypes[kind], result);
  return next;
}
async function remove(api: Api, kind: Kind, item: Data) {
  const { id, revision } = refOf(item);
  const result = await api.request(route('deleteConfig', { kind, configId: id }), undefined, {
    [HEADERS.ifMatch]: String(revision),
  });
  validate('ConfigDeletion', result);
  const deletion = result as ConfigDeletion;
  if (deletion.kind !== kind || deletion.id !== id || deletion.revision !== revision)
    throw new Failure('protocol.identity', 'Deletion belongs to another configuration');
}

/** Publishes the families whose recipes a change of grants changes. */
async function publishGrants(api: Api, knowledge: Knowledge, grants: { base: Ref; wanted: ReadonlySet<string> }[]) {
  const bases = new Set([...knowledge.bases.map((base) => String(base.id)), ...grants.map(({ base }) => base.id)]);
  for (const family of knowledge.families) {
    const next = grants.reduce((value, { base, wanted }) => withGrants(value, base, wanted, bases), family);
    if (!equal(next, family)) await publish(api, 'recipeFamilies', next, family);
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
  id: RETRIEVAL,
  version: '1.0.0',
  streaming: false,
  sideEffect: 'none',
  inputSchema: closed(
    {
      query: { type: 'string', minLength: 1, maxLength: 8192 },
      limit: { type: 'integer', minimum: 1, maximum: 50 },
    },
    ['query'],
  ),
  outputSchema: closed(
    {
      passages: {
        type: 'array',
        maxItems: 50,
        items: closed(
          {
            text: { type: 'string', minLength: 1 },
            truncated: { type: 'boolean' },
            title: text,
            location: text,
            url: text,
            score: { type: 'number' },
          },
          ['text'],
        ),
      },
    },
    ['passages'],
  ),
  parametersSchema: { type: 'object' },
};

/** Adds a service and lets the gateway call it. */
export async function addService(
  api: Api,
  knowledge: Knowledge,
  service: { id: string; driver: string; endpoint: string },
) {
  if (!knowledge.capability) await publish(api, 'capabilities', capability);
  const saved = await publish(api, 'instances', {
    ...service,
    resourceGroup: service.id,
    maxConcurrency: 4,
    parameters: {},
  });
  if (knowledge.policies.has(service.id)) return saved;
  const policy = {
    id: service.id,
    revision: 1,
    instance: refOf(saved),
    enabled: true,
    locality: locality(service.endpoint),
    probe: { enabled: true, intervalSeconds: 3600 },
  };
  await send(api, publication('instancePolicies', policy, 0, operationId()));
  return saved;
}
/** Where an address is, for the gateway's rules about what may leave this machine or this network. */
export function locality(endpoint: string): 'local' | 'lan' | 'external' {
  if (endpoint.startsWith('file:')) return 'local';
  let host = '';
  try {
    host = new URL(endpoint).hostname.replace(/^\[|\]$/g, '');
  } catch {
    return 'external';
  }
  if (host === 'localhost' || host === '::1' || /^127\./.test(host)) return 'local';
  if (
    /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(host) ||
    /^f[cd]/i.test(host.includes(':') ? host : '') ||
    /\.(local|lan|internal)$/.test(host) ||
    !/[.:]/.test(host)
  )
    return 'lan';
  return 'external';
}
/** Saves a service; its bases follow to the new revision, and the recipes to theirs. */
export async function saveService(api: Api, knowledge: Knowledge, body: Data) {
  const current = knowledge.services.find((service) => service.id === body.id);
  const saved = await publish(api, 'instances', body, current);
  const grants = [];
  for (const base of basesOf(knowledge, String(saved.id))) {
    const next = await publish(api, 'capabilityBindings', { ...base, instance: refOf(saved) }, base);
    grants.push({ base: refOf(next), wanted: grantedTo(knowledge, String(base.id)) });
  }
  await publishGrants(api, knowledge, grants);
}
export const deleteService = (api: Api, service: Data) => remove(api, 'instances', service);

/** Saves a base and which recipes may search it. */
export async function saveBase(
  api: Api,
  knowledge: Knowledge,
  base: { id: string; service: string; parameters: Data },
  wanted: ReadonlySet<string>,
) {
  const current = knowledge.bases.find((item) => item.id === base.id);
  const service = knowledge.services.find((item) => item.id === base.service);
  if (!service || !knowledge.capability) throw new Failure('config.missing', 'The service is no longer listed', true);
  const body: Data = {
    ...knowledgeLimits,
    ...current,
    id: base.id,
    capability: refOf(knowledge.capability),
    instance: refOf(service),
    parameters: base.parameters,
  };
  const saved =
    current && equal({ ...body, revision: current.revision }, current)
      ? current
      : await publish(api, 'capabilityBindings', body, current);
  await publishGrants(api, knowledge, [{ base: refOf(saved), wanted }]);
}
/** Deletes a base after the recipes that search it have given it up. */
export async function deleteBase(api: Api, knowledge: Knowledge, base: Data) {
  await publishGrants(api, knowledge, [{ base: refOf(base), wanted: new Set() }]);
  await remove(api, 'capabilityBindings', base);
}

/** A collection of documents a service has: a dataset, or a wiki's namespace. */
export interface Collection {
  id: string | number;
  name: string;
  documents?: number;
}
export function collections(probe: unknown): Collection[] {
  const observation = object(probe) ? probe.observation : undefined;
  const items = object(observation) && Array.isArray(observation.collections) ? observation.collections : [];
  return items.filter(object).map((item) => ({
    id: typeof item.id === 'number' ? item.id : String(item.id),
    name: String(item.name ?? ''),
    ...(typeof item.documents === 'number' ? { documents: item.documents } : {}),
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
  const observation = object(probe) ? probe.observation : undefined;
  const items = object(observation) && Array.isArray(observation.indexes) ? observation.indexes : [];
  return items.filter(object).map((item) => ({
    base: String(item.base),
    passages: Number(item.passages),
    waiting: Number(item.waiting),
    ...(typeof item.notes === 'number' ? { notes: item.notes } : {}),
    ...(typeof item.error === 'string' ? { error: item.error } : {}),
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
export const probe = (api: Api, instance: Ref) => send(api, { operation: 'instances/probe', input: { instance } });
