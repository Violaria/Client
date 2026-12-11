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
  validate('TerminalInteraction', m.request.Operation);
  const op = m.request.Operation as { Kind: string; Data: string };
  if (op.Kind === 'Input' && !bytes(op.Data, ProtocolLimits.PtyInputBytes).length) throw identity();
  if (BigInt(m.request.Sequence) < 1n || BigInt(m.request.Sequence) > BigInt(ProtocolLimits.JobInteractions))
    throw identity();
  return m;
}
export function receipt(m: Mutation, raw: unknown, session: string) {
  validate('JobInteractionReceipt', raw);
  const ack = raw as JobInteractionReceipt;
  if (ack.Preview.Kind !== 'JobInteraction') throw identity();
  const plan = ack.Preview.JobInteraction;
  const result = view(ack.Value).view;
  sameIdentity(m.identity, result.Identity);
  const op = m.request.Operation as { Kind: string; Size: unknown };
  if (
    m.identity.SessionId !== session ||
    plan.JobId !== m.identity.JobId ||
    !equal(plan.Request, m.request) ||
    ack.Preview.Digest !== digest(plan) ||
    result.AppliedSequence !== m.request.Sequence ||
    (op.Kind === 'Resize' && !equal(result.Size, op.Size))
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
      pendingBytes: ProtocolLimits.RequestBytes,
      request: (p) => {
        if (p.mutation.identity.SessionId !== p.session || p.mutation.identity.JobId !== job) throw identity();
        return request(p);
      },
    });
  }
}
