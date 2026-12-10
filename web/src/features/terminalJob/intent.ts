import { ProtocolLimits } from '@armillary/protocol';
import type { PtyIdentity, JobInteractionRequest, JobInteractionReceipt } from '@armillary/protocol';
import type { StoragePort, Exclusive } from '../../app/state.ts';
import { MutationSubmissions } from '../../app/mutation.ts';
import type { MutationPending } from '../../app/mutation.ts';
import { validate } from '../../protocol.ts';
import { equal } from '../configuration/editor.ts';
import { digest } from '../../digest.ts';
import { bytes, identity, sameIdentity, view } from './model.ts';

export interface Mutation {
  identity: PtyIdentity;
  request: JobInteractionRequest;
}
export function mutation(raw: unknown): Mutation {
  if (!raw || typeof raw !== 'object' || Object.keys(raw).some((key) => !['identity', 'request'].includes(key)))
    throw identity();
  const m = raw as Mutation;
  validate('PtyIdentity', m.identity);
  validate('JobInteractionRequest', m.request);
  validate('TerminalInteraction', m.request.operation);
  const op = m.request.operation as { kind: string; data: string };
  if (op.kind === 'input' && !bytes(op.data, ProtocolLimits.ptyInputBytes).length) throw identity();
  if (BigInt(m.request.sequence) < 1n || BigInt(m.request.sequence) > BigInt(ProtocolLimits.jobInteractions))
    throw identity();
  return m;
}
export function receipt(m: Mutation, raw: unknown, session: string) {
  validate('JobInteractionReceipt', raw);
  const ack = raw as JobInteractionReceipt;
  if (ack.preview.kind !== 'jobInteraction') throw identity();
  const plan = ack.preview.jobInteraction;
  const result = view(ack.value).view;
  sameIdentity(m.identity, result.identity);
  const op = m.request.operation as { kind: string; size: unknown };
  if (
    m.identity.sessionId !== session ||
    plan.jobId !== m.identity.jobId ||
    !equal(plan.request, m.request) ||
    ack.preview.digest !== digest(plan) ||
    result.appliedSequence !== m.request.sequence ||
    (op.kind === 'resize' && !equal(result.size, op.size))
  )
    throw identity();
}
export class TerminalSubmissions extends MutationSubmissions<Mutation> {
  constructor(
    storage: StoragePort,
    scope: string,
    exclusive: Exclusive,
    job: string,
    request: (p: MutationPending<Mutation>) => Promise<unknown>,
  ) {
    super(storage, JSON.stringify([scope, job]), exclusive, {
      namespace: 'terminal',
      mutation,
      receipt,
      retainRejected: true,
      pendingBytes: ProtocolLimits.requestBytes,
      request: (p) => {
        if (p.mutation.identity.sessionId !== p.session || p.mutation.identity.jobId !== job) throw identity();
        return request(p);
      },
    });
  }
}
