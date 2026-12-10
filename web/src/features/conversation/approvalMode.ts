import type { ApprovalMode, ApprovalView, SessionApprovalMode } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** The name of each approval mode, by its message. */
export const approvalModeName = {
  ask: 'approvalModeAsk',
  auto: 'approvalModeAuto',
  approveAll: 'approvalModeApproveAll',
  plan: 'approvalModePlan',
} as const satisfies Record<ApprovalMode, string>;

/** Sets the Session's approval mode; `approveAll` also approves the waiting requests. */
export async function setApprovalMode(api: Api, session: string, mode: ApprovalMode): Promise<SessionApprovalMode> {
  const value = await api.request(route('setApprovalMode', { sessionId: session }), { mode });
  validate('SessionApprovalMode', value);
  return value as SessionApprovalMode;
}

/** The calls no person approved. */
export function automaticCalls(approvals: readonly ApprovalView[]): ReadonlySet<string> {
  return new Set(
    approvals.filter(({ decider }) => decider && decider.kind !== 'operator').map((approval) => approval.call.id),
  );
}
