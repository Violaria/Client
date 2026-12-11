import { MemoryOperations, ProtocolLimits } from '@armillary/protocol';
import type { MemoryArchiveAccess, MemorySourceRef, SourceMemoryContext } from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { tableRoute } from '../../routes.ts';
export type Operation = (typeof MemoryOperations)[number][0];
/** The Session and the submission key a transient transfer or grant delivers to. One that names neither cannot be submitted. */
export function transientDelivery(target: { SessionId?: string; SubmissionKey?: string }): {
  session: string;
  key: string;
} {
  if (typeof target.SessionId !== 'string' || typeof target.SubmissionKey !== 'string') {
    throw new Failure('Protocol.Invalid', 'Transient transfer names no Session or submission key');
  }
  return { session: target.SessionId, key: target.SubmissionKey };
}
export const defaultPlan = {
  LexicalCandidates: 50,
  DenseCandidates: 0,
  ResultLimit: 20,
  RankConstant: 60,
  LexicalWeight: 1,
  DenseWeight: 0,
  VectorFailure: 'Error',
  RerankFailure: 'Error',
  RerankCandidates: 0,
  ExpandParent: true,
  NeighborChunks: 0,
  MaxEvidenceBytes: 8192,
};
/** Adds vector search, for an index that has vectors. */
export const hybridPlan = {
  ...defaultPlan,
  DenseCandidates: 50,
  DenseWeight: 1,
  VectorFailure: 'Lexical',
};
/** A rebuild that states nothing follows the archive's own configuration. */
export const defaultRebuild = {};
type Data = Record<string, any>;
const ordered = (v: unknown): unknown =>
  Array.isArray(v)
    ? v.map(ordered)
    : v && typeof v === 'object'
      ? Object.fromEntries(
          Object.entries(v)
            .sort(([a], [b]) => a.localeCompare(b))
            .map(([k, x]) => [k, ordered(x)]),
        )
      : v;
const same = (a: unknown, b: unknown) => JSON.stringify(ordered(a)) === JSON.stringify(ordered(b));
function localSpaces(value: unknown, authority: string): boolean {
  if (Array.isArray(value)) return value.every((v) => localSpaces(v, authority));
  if (value && typeof value === 'object') {
    const object = value as Data;
    if (object.Space?.Authority !== undefined && object.Space.Authority !== authority) return false;
    return Object.values(object).every((v) => localSpaces(v, authority));
  }
  return true;
}
export function validateResponse(operation: Operation, input: Data, value: Data, authority: string): void {
  const grant = (v: Data) =>
    same(v.Archive, input.Archive) &&
    v.WorkspaceId === input.WorkspaceId &&
    (v.Definition.Kind === 'Export' ? v.Definition.SourceSpace.Authority : v.Definition.DestinationSpace.Authority) ===
      authority;
  let valid = true;
  switch (operation) {
    case 'Federation/Identity':
      valid = value.Authority === authority;
      break;
    case 'Federation/Grants/Create':
      valid = grant(value) && same(value.Definition, input.Grant);
      break;
    case 'Federation/Grants/Status':
    case 'Federation/Grants/Revoke':
      valid = grant(value) && value.Id === input.GrantId;
      break;
    case 'Federation/Grants/List':
      valid = value.Space.Authority === authority && value.Items.every(grant);
      break;
    case 'Federation/Export':
      valid =
        value.Identity.Authority === authority &&
        value.Payload.SourceSpace.Authority === authority &&
        value.Payload.ExportId === input.GrantId &&
        value.Payload.Records.every((r: Data) =>
          same((r.Kind === 'Active' ? r.Document.Version.Source : r.Source).Space, value.Payload.SourceSpace),
        );
      break;
    case 'Federation/Receive': {
      const p = input.Packet.Payload;
      valid =
        p.DestinationSpace.Authority === authority &&
        value.GrantId === p.GrantId &&
        value.ExportId === p.ExportId &&
        value.Sequence === p.Sequence &&
        value.Mode === p.Mode &&
        value.Items.every(
          (i: Data) => same(i.Origin.Space, p.SourceSpace) && (!i.Source || same(i.Source.Space, p.DestinationSpace)),
        );
      break;
    }
    default:
      valid = localSpaces(value, authority);
      if (operation === 'Sources/Import' || operation === 'Sources/Delete')
        valid &&= value.Source.SourceId === input.Source.SourceId;
      if (operation === 'Sources/Read') valid &&= !value.Document || same(value.Document.Version.Source, input.Source);
      if (operation === 'Citations/Read')
        valid &&= !value.Evidence || same(value.Evidence.Citation, input.Read.Citation);
      if (operation === 'Queries/Status') valid &&= value.Id === input.QueryId;
      if (operation === 'Queries/Page') valid &&= value.Receipt.Id === input.Page.QueryId;
      if (operation.endsWith('/Retry') || operation.endsWith('/Cancel')) valid &&= value.Id === input.Lease.Id;
      if (operation === 'Backfill')
        valid &&= value.OperationId === input.Backfill.OperationId && value.SessionId === input.Backfill.SessionId;
  }
  if (!valid) throw new Failure('Protocol.Identity', 'Memory response has a different authority, source or operation');
}
export class MemoryClient {
  readonly api: Api;
  constructor(api: Api) {
    this.api = api;
  }
  async call<T>(operation: Operation, input: MemoryArchiveAccess & Record<string, unknown>): Promise<T> {
    if (
      !supports(this.api, 'SourceBackedMemory') ||
      (operation.startsWith('Federation/') && !supports(this.api, 'SourceMemoryFederation'))
    )
      throw new Failure('Memory.Unsupported', 'Host does not support this memory operation', true);
    const contract = MemoryOperations.find((r) => r[0] === operation);
    if (!contract) throw new Failure('Memory.OperationNotFound', 'Unknown operation', true);
    validate(contract[1], input);
    if (new TextEncoder().encode(JSON.stringify(input)).length > ProtocolLimits.MemoryRequestBytes)
      throw new Failure('Request.TooLarge', 'Memory request exceeds its size limit', true);
    const result = await this.api.request(tableRoute(contract), input);
    validate(contract[2], result);
    validateResponse(operation, input, result as Data, this.api.hostId);
    return result as T;
  }
}
export class MemoryMutation {
  private busy = false;
  pending?: { operation: Operation; input: MemoryArchiveAccess & Record<string, unknown>; attempts: number };
  readonly client: MemoryClient;
  constructor(client: MemoryClient) {
    this.client = client;
  }
  async send<T>(operation: Operation, input: MemoryArchiveAccess & Record<string, unknown>): Promise<T> {
    if (this.busy) throw new Failure('Memory.Pending', 'A memory request is already in flight');
    if (this.pending && (!same(this.pending.input, input) || this.pending.operation !== operation))
      throw new Failure('Memory.Pending', 'Retry the unchanged memory request before editing');
    const contract = MemoryOperations.find((r) => r[0] === operation);
    if (!contract) throw new Failure('Memory.OperationNotFound', 'Unknown operation', true);
    validate(contract[1], input);
    if (new TextEncoder().encode(JSON.stringify(input)).length > ProtocolLimits.MemoryRequestBytes)
      throw new Failure('Request.TooLarge', 'Memory request exceeds its size limit', true);
    this.pending ??= { operation, input: structuredClone(input), attempts: 0 };
    this.pending.attempts++;
    this.busy = true;
    try {
      const result = await this.client.call<T>(operation, this.pending.input);
      this.pending = undefined;
      return result;
    } catch (error) {
      if (error instanceof Failure && error.rejected && this.pending?.attempts === 1) this.pending = undefined;
      throw error;
    } finally {
      this.busy = false;
    }
  }
  retry<T>(): Promise<T> {
    if (!this.pending) throw new Failure('Memory.Pending', 'No pending memory request');
    return this.send(this.pending.operation, this.pending.input);
  }
}
export function contextOwns(context: SourceMemoryContext, session: string, runs: { id: string }[]): void {
  validate('SourceMemoryContext', context);
  if (context.SessionId !== session || !runs.some((r) => r.id === context.RunId) || context.Execution)
    throw new Failure('Protocol.Identity', 'Main source context has a different owner');
}
export function sourceKey(source: MemorySourceRef): string {
  return `${source.Space.Authority}/${source.Space.SpaceId}/${source.SourceId}@${source.Revision}:${source.Epoch}`;
}

export function decodeOriginal(bytes: Uint8Array, maxBytes: number): string {
  if (bytes.byteLength > maxBytes) throw new Failure('Memory.Quota', 'Original exceeds archive source limit', true);
  try {
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    throw new Failure('Memory.Encoding', 'Original file is not valid UTF-8', true);
  }
}
