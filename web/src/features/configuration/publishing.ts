import { ProtocolHeaders } from '@armillary/protocol';
import type { ConfigDeletion } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
import { configTypes } from '../../configSchemas.ts';
import type { Data, Kind } from './editor.ts';
import { newest } from './schema.ts';
import { naturalOrder } from './roster.ts';

/** Every saved revision, including older references used by drafts and schedules. */
export async function revisions(api: Api, kind: Kind, signal?: AbortSignal) {
  const items = await api.request(route('ListConfig', { Kind: kind }), undefined, {}, signal ? { signal } : undefined);
  if (!Array.isArray(items)) throw new Failure('Protocol.Invalid', 'Invalid configuration list');
  items.forEach((item) => validate(configTypes[kind], item));
  return items as Data[];
}

/** The newest revision of each configuration of `kind`. */
export const listed = async (api: Api, kind: Kind, signal?: AbortSignal) => {
  return newest(await revisions(api, kind, signal)).sort((a, b) => naturalOrder(String(a.Id), String(b.Id)));
};

/** Publishes `body` as the revision after the newest one, and returns it. */
export async function publish(api: Api, kind: Kind, body: Data, current?: Data): Promise<Data> {
  const expected = Number(current?.Revision ?? 0);
  const next = { ...body, Revision: expected + 1 };
  const result = await api.request(route('PublishConfig', { Kind: kind }), next, {
    [ProtocolHeaders.IfMatch]: String(expected),
  });
  validate(configTypes[kind], result);
  return next;
}
/** Deletes `item` at the revision it shows. */
export async function remove(api: Api, kind: Kind, item: Data) {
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
