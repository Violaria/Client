import type { Api } from '../../api.ts';
import { services, connections } from '../configuration/services.ts';
import { equal, object, type Data } from '../configuration/editor.ts';
import { listed, publish, remove } from '../configuration/publishing.ts';
import { MAIL, isMailbox, mailCapability, mailLimits } from '../configuration/mail.ts';
import { listAll } from '../gateway/routing.ts';
import { operationId, publication, send } from '../gateway/client.ts';

/** A mailbox: the account on a mail service and the binding recipes choose it by. */
export interface Mailbox {
  instance: Data;
  binding?: Data;
}
/** What the Host has of mailboxes: newest revisions only. */
export interface Mailboxes {
  /** The drivers of mail services. */
  drivers: string[];
  boxes: Mailbox[];
  capability?: Data;
  policies: Set<string>;
  /** The newest revision of every backend instance, whose names a new mailbox may not repeat. */
  instances: Data[];
  /** The IDs of every binding, which a new mailbox may not take. */
  bindingIds: Set<string>;
}
const refOf = (item: Data) => ({ Id: String(item.Id) });
export const exactOf = (item: Data) => ({ Id: String(item.Id), Revision: Number(item.Revision) });

export async function loadMailboxes(api: Api): Promise<Mailboxes> {
  const [catalog, instances, bindings, capabilities, policies] = await Promise.all([
    services(api),
    listed(api, 'Instances'),
    listed(api, 'CapabilityBindings'),
    listed(api, 'Capabilities'),
    listAll(api, 'InstancePolicies'),
  ]);
  const drivers = catalog.MailAccounts.Drivers;
  const boxes = bindings.filter(isMailbox);
  return {
    drivers,
    boxes: connections(catalog.MailAccounts, instances).map((instance) => {
      const binding = boxes.find((item) => object(item.Instance) && item.Instance.Id === instance.Id);
      return binding ? { instance, binding } : { instance };
    }),
    capability: capabilities.find((capability) => capability.Id === MAIL),
    policies: new Set(policies.flatMap((policy) => (object(policy.Instance) ? [String(policy.Instance.Id)] : []))),
    instances,
    bindingIds: new Set(bindings.map((binding) => String(binding.Id))),
  };
}

/** Adds a mailbox: its account, the gateway's policy for it and its binding. */
export async function addMailbox(
  api: Api,
  mailboxes: Mailboxes,
  box: { id: string; name: string; driver: string; endpoint: string },
) {
  const capability = mailboxes.capability ?? (await publish(api, 'Capabilities', mailCapability));
  const instance = await publish(api, 'Instances', {
    Id: box.id,
    DisplayName: box.name,
    Driver: box.driver,
    Endpoint: box.endpoint,
    ResourceGroup: `${box.driver}@${box.name}`,
    MaxConcurrency: 2,
    Parameters: {},
  });
  if (!mailboxes.policies.has(box.id))
    await send(
      api,
      publication(
        'InstancePolicies',
        {
          Id: box.id,
          Revision: 1,
          Instance: refOf(instance),
          Enabled: true,
          Probe: { Enabled: true, IntervalSeconds: 3600 },
        },
        0,
        operationId(),
      ),
    );
  await publish(api, 'CapabilityBindings', {
    ...mailLimits,
    Id: box.name,
    Capability: refOf(capability),
    Instance: refOf(instance),
    Parameters: {},
  });
}
/** Saves a mailbox's account and binding, each only when it changed. */
export async function saveMailbox(api: Api, mailboxes: Mailboxes, box: Mailbox, instance: Data, parameters: Data) {
  if (!equal(instance, box.instance)) await publish(api, 'Instances', instance, box.instance);
  const capability = mailboxes.capability ?? (await publish(api, 'Capabilities', mailCapability));
  const body: Data = {
    ...mailLimits,
    ...box.binding,
    Id: String(box.binding?.Id ?? box.instance.DisplayName ?? box.instance.Id),
    Capability: refOf(capability),
    Instance: refOf(box.instance),
    Parameters: parameters,
  };
  if (!box.binding || !equal({ ...body, Revision: box.binding.Revision }, box.binding))
    await publish(api, 'CapabilityBindings', body, box.binding);
}
/** Deletes a mailbox: its binding, then its account. */
export async function deleteMailbox(api: Api, box: Mailbox) {
  if (box.binding) await remove(api, 'CapabilityBindings', box.binding);
  await remove(api, 'Instances', box.instance);
}

/** What a test of a mailbox read: the account, its sending addresses and folders. */
export interface Found {
  account?: string;
  identities: { email: string; name?: string }[];
  folders: { id: string; name: string; messages?: number; unread?: number }[];
}
export function found(probe: unknown): Found {
  const observation = object(probe) && object(probe.Observation) ? probe.Observation : {};
  const list = (value: unknown) => (Array.isArray(value) ? value.filter(object) : []);
  return {
    ...(typeof observation.Account === 'string' && observation.Account ? { account: observation.Account } : {}),
    identities: list(observation.Identities).map((item) => ({
      email: String(item.Email),
      ...(typeof item.Name === 'string' ? { name: item.Name } : {}),
    })),
    folders: list(observation.Collections).map((item) => ({
      id: String(item.Id),
      name: String(item.Name ?? item.Id),
      ...(typeof item.Messages === 'number' ? { messages: item.Messages } : {}),
      ...(typeof item.Unread === 'number' ? { unread: item.Unread } : {}),
    })),
  };
}
