import { MemoryOperations, ProtocolLimits } from '@armillary/protocol';
import type { MemoryArchiveAccess, MemorySourceRef, SourceMemoryContext } from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { tableRoute } from '../../routes.ts';
export type Operation = (typeof MemoryOperations)[number][0];
/** The Session and the submission key a transient transfer or grant delivers to. One that names neither cannot be submitted. */
export function transientDelivery(target: { sessionId?: string; submissionKey?: string }): {
  session: string;
  key: string;
} {
  if (typeof target.sessionId !== 'string' || typeof target.submissionKey !== 'string') {
    throw new Failure('protocol.invalid', 'Transient transfer names no Session or submission key');
  }
  return { session: target.sessionId, key: target.submissionKey };
}
export const defaultPlan = {
  lexicalCandidates: 50,
  denseCandidates: 0,
  resultLimit: 20,
  rankConstant: 60,
  lexicalWeight: 1,
  denseWeight: 0,
  vectorFailure: 'error',
  rerankFailure: 'error',
  rerankCandidates: 0,
  expandParent: true,
  neighborChunks: 0,
  maxEvidenceBytes: 8192,
};
/** Adds vector search, for an index that has vectors. */
export const hybridPlan = {
  ...defaultPlan,
  denseCandidates: 50,
  denseWeight: 1,
  vectorFailure: 'lexical',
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
    if (object.space?.authority !== undefined && object.space.authority !== authority) return false;
    return Object.values(object).every((v) => localSpaces(v, authority));
  }
  return true;
}
export function validateResponse(operation: Operation, input: Data, value: Data, authority: string): void {
  const grant = (v: Data) =>
    same(v.archive, input.archive) &&
    v.workspaceId === input.workspaceId &&
    (v.definition.kind === 'export' ? v.definition.sourceSpace.authority : v.definition.destinationSpace.authority) ===
      authority;
  let valid = true;
  switch (operation) {
    case 'federation/identity':
      valid = value.authority === authority;
      break;
    case 'federation/grants/create':
      valid = grant(value) && same(value.definition, input.grant);
      break;
    case 'federation/grants/status':
    case 'federation/grants/revoke':
      valid = grant(value) && value.id === input.grantId;
      break;
    case 'federation/grants/list':
      valid = value.space.authority === authority && value.items.every(grant);
      break;
    case 'federation/export':
      valid =
        value.identity.authority === authority &&
        value.payload.sourceSpace.authority === authority &&
        value.payload.exportId === input.grantId &&
        value.payload.records.every((r: Data) =>
          same((r.kind === 'active' ? r.document.version.source : r.source).space, value.payload.sourceSpace),
        );
      break;
    case 'federation/receive': {
      const p = input.packet.payload;
      valid =
        p.destinationSpace.authority === authority &&
        value.grantId === p.grantId &&
        value.exportId === p.exportId &&
        value.sequence === p.sequence &&
        value.mode === p.mode &&
        value.items.every(
          (i: Data) => same(i.origin.space, p.sourceSpace) && (!i.source || same(i.source.space, p.destinationSpace)),
        );
      break;
    }
    default:
      valid = localSpaces(value, authority);
      if (operation === 'sources/import' || operation === 'sources/delete')
        valid &&= value.source.sourceId === input.source.sourceId;
      if (operation === 'sources/read') valid &&= !value.document || same(value.document.version.source, input.source);
      if (operation === 'citations/read')
        valid &&= !value.evidence || same(value.evidence.citation, input.read.citation);
      if (operation === 'queries/status') valid &&= value.id === input.queryId;
      if (operation === 'queries/page') valid &&= value.receipt.id === input.page.queryId;
      if (operation.endsWith('/retry') || operation.endsWith('/cancel')) valid &&= value.id === input.lease.id;
      if (operation === 'backfill')
        valid &&= value.operationId === input.backfill.operationId && value.sessionId === input.backfill.sessionId;
  }
  if (!valid) throw new Failure('protocol.identity', 'Memory response has a different authority, source or operation');
}
export class MemoryClient {
  readonly api: Api;
  constructor(api: Api) {
    this.api = api;
  }
  async call<T>(operation: Operation, input: MemoryArchiveAccess & Record<string, unknown>): Promise<T> {
    if (
      !supports(this.api, 'sourceBackedMemory') ||
      (operation.startsWith('federation/') && !supports(this.api, 'sourceMemoryFederation'))
    )
      throw new Failure('memory.unsupported', 'Host does not support this memory operation', true);
    const contract = MemoryOperations.find((r) => r[0] === operation);
    if (!contract) throw new Failure('memory.operationNotFound', 'Unknown operation', true);
    validate(contract[1], input);
    if (new TextEncoder().encode(JSON.stringify(input)).length > ProtocolLimits.memoryRequestBytes)
      throw new Failure('request.tooLarge', 'Memory request exceeds its size limit', true);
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
    if (this.busy) throw new Failure('memory.pending', 'A memory request is already in flight');
    if (this.pending && (!same(this.pending.input, input) || this.pending.operation !== operation))
      throw new Failure('memory.pending', 'Retry the unchanged memory request before editing');
    const contract = MemoryOperations.find((r) => r[0] === operation);
    if (!contract) throw new Failure('memory.operationNotFound', 'Unknown operation', true);
    validate(contract[1], input);
    if (new TextEncoder().encode(JSON.stringify(input)).length > ProtocolLimits.memoryRequestBytes)
      throw new Failure('request.tooLarge', 'Memory request exceeds its size limit', true);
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
    if (!this.pending) throw new Failure('memory.pending', 'No pending memory request');
    return this.send(this.pending.operation, this.pending.input);
  }
}
export function contextOwns(context: SourceMemoryContext, session: string, runs: { id: string }[]): void {
  validate('SourceMemoryContext', context);
  if (context.sessionId !== session || !runs.some((r) => r.id === context.runId) || context.execution)
    throw new Failure('protocol.identity', 'Main source context has a different owner');
}
export function sourceKey(source: MemorySourceRef): string {
  return `${source.space.authority}/${source.space.spaceId}/${source.sourceId}@${source.revision}:${source.epoch}`;
}

export function decodeOriginal(bytes: Uint8Array, maxBytes: number): string {
  if (bytes.byteLength > maxBytes) throw new Failure('memory.quota', 'Original exceeds archive source limit', true);
  try {
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    throw new Failure('memory.encoding', 'Original file is not valid UTF-8', true);
  }
}
