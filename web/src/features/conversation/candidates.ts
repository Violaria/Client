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

const identity = () => new Failure('Protocol.Identity', 'Candidate response differs from the requested execution');
export function candidatePage(value: unknown, session: string, after: number): ModelSelectionPage {
  validate('ModelSelectionPage', value);
  const page = value as ModelSelectionPage;
  let previous = after;
  for (const item of page.Items) {
    if (
      item.Owner.Kind === 'Host' ||
      !('SessionId' in item.Owner) ||
      item.Owner.SessionId !== session ||
      item.Sequence <= previous
    )
      throw identity();
    previous = item.Sequence;
  }
  if (page.NextSequence !== undefined && (!page.Items.length || page.NextSequence !== previous)) throw identity();
  return page;
}
export function candidateDetail(value: unknown, session: string, attempt: string): ModelSelectionDetail {
  validate('ModelSelectionDetail', value);
  const detail = value as ModelSelectionDetail;
  candidatePage({ Items: [detail.Selection] }, session, 0);
  if (detail.Selection.AttemptId !== attempt) throw identity();
  const ids = new Set(detail.Candidates.map((c) => c.Id)),
    indices = new Set(detail.Candidates.map((c) => c.Index));
  if (
    ids.size !== detail.Candidates.length ||
    indices.size !== detail.Candidates.length ||
    (detail.Selection.CandidateId !== undefined && !ids.has(detail.Selection.CandidateId))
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
        ? route('ChooseModelCandidate', { SessionId: session, AttemptId: change.attempt })
        : route('RecoverRunCandidates', { SessionId: session, RunId: change.run }),
    body: change.request,
  };
}
function receipt(m: CandidateMutation, value: unknown, session: string): void {
  if (m.kind === 'recover') {
    validate('RunView', value);
    const run = value as RunView;
    if (run.SessionId !== session || run.Id !== m.run) throw identity();
  } else {
    validate('ModelSelectionSummary', value);
    const s = value as ModelSelectionSummary;
    candidatePage({ Items: [s] }, session, 0);
    if (
      s.AttemptId !== m.attempt ||
      s.ResultDigest !== m.request.ResultDigest ||
      s.CandidateId !== m.request.CandidateId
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
