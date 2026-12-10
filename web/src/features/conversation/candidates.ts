import type {
  ModelSelectionPage,
  ModelSelectionDetail,
  ModelSelectionSummary,
  ModelCandidateDecision,
  RunCandidateRecoveryRequest,
  RunView,
} from '@armillary/protocol';
import type { StoragePort, Exclusive } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import { MutationSubmissions } from '../../app/mutation.ts';
import type { MutationPending } from '../../app/mutation.ts';

const identity = () => new Failure('protocol.identity', 'Candidate response differs from the requested execution');
export function candidatePage(value: unknown, session: string, after: number): ModelSelectionPage {
  validate('ModelSelectionPage', value);
  const page = value as ModelSelectionPage;
  let previous = after;
  for (const item of page.items) {
    if (
      item.owner.kind === 'host' ||
      !('sessionId' in item.owner) ||
      item.owner.sessionId !== session ||
      item.sequence <= previous
    )
      throw identity();
    previous = item.sequence;
  }
  if (page.nextSequence !== undefined && (!page.items.length || page.nextSequence !== previous)) throw identity();
  return page;
}
export function candidateDetail(value: unknown, session: string, attempt: string): ModelSelectionDetail {
  validate('ModelSelectionDetail', value);
  const detail = value as ModelSelectionDetail;
  candidatePage({ items: [detail.selection] }, session, 0);
  if (detail.selection.attemptId !== attempt) throw identity();
  const ids = new Set(detail.candidates.map((c) => c.id)),
    indices = new Set(detail.candidates.map((c) => c.index));
  if (
    ids.size !== detail.candidates.length ||
    indices.size !== detail.candidates.length ||
    (detail.selection.candidateId !== undefined && !ids.has(detail.selection.candidateId))
  )
    throw identity();
  return detail;
}
export type CandidateMutation =
  | { kind: 'choose'; attempt: string; request: ModelCandidateDecision }
  | { kind: 'recover'; run: string; request: RunCandidateRecoveryRequest };
export type CandidatePending = MutationPending<CandidateMutation>;
function mutation(value: unknown): CandidateMutation {
  if (!value || typeof value !== 'object') throw identity();
  const m = value as CandidateMutation;
  if (m.kind !== 'choose' && m.kind !== 'recover') throw identity();
  const id = m.kind === 'choose' ? m.attempt : m.run;
  if (
    typeof id !== 'string' ||
    !id ||
    id.length > 512 ||
    Object.keys(m).some((k) => !['kind', 'request', m.kind === 'choose' ? 'attempt' : 'run'].includes(k))
  )
    throw identity();
  validate(m.kind === 'choose' ? 'ModelCandidateDecision' : 'RunCandidateRecoveryRequest', m.request);
  return m;
}
/** The request that performs a candidate mutation in a Session. */
export function candidateRoute(session: string, value: CandidateMutation): { target: Route; body: unknown } {
  const change = mutation(value);
  return {
    target:
      change.kind === 'choose'
        ? route('chooseModelCandidate', { sessionId: session, attemptId: change.attempt })
        : route('recoverRunCandidates', { sessionId: session, runId: change.run }),
    body: change.request,
  };
}
function receipt(m: CandidateMutation, value: unknown, session: string): void {
  if (m.kind === 'recover') {
    validate('RunView', value);
    const run = value as RunView;
    if (run.sessionId !== session || run.id !== m.run) throw identity();
  } else {
    validate('ModelSelectionSummary', value);
    const s = value as ModelSelectionSummary;
    candidatePage({ items: [s] }, session, 0);
    if (
      s.attemptId !== m.attempt ||
      s.resultDigest !== m.request.resultDigest ||
      s.candidateId !== m.request.candidateId
    )
      throw identity();
  }
}
/** Candidate receipts share the durable mutation boundary with terminal operations. */
export class CandidateSubmissions extends MutationSubmissions<CandidateMutation> {
  constructor(
    storage: StoragePort,
    scope: string,
    exclusive: Exclusive,
    request: (p: CandidatePending) => Promise<unknown>,
  ) {
    super(storage, scope, exclusive, { namespace: 'candidate', mutation, receipt, request });
  }
}
