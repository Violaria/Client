import type { ApprovalMode, ApprovalView, SessionApprovalMode } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** The name of each approval mode, by its message. */
export const approvalModeName = {
  Ask: 'approvalModeAsk',
  Auto: 'approvalModeAuto',
  ApproveAll: 'approvalModeApproveAll',
  Plan: 'approvalModePlan',
} as const satisfies Record<ApprovalMode, string>;

/** Sets the Session's approval mode; `approveAll` also approves the waiting requests. */
export async function setApprovalMode(api: Api, session: string, mode: ApprovalMode): Promise<SessionApprovalMode> {
  const value = await api.request(route('SetApprovalMode', { SessionId: session }), { Mode: mode });
  validate('SessionApprovalMode', value);
  return value as SessionApprovalMode;
}

/** The calls no person approved. */
export function automaticCalls(approvals: readonly ApprovalView[]): ReadonlySet<string> {
  return new Set(
    approvals
      .filter(({ Decider: decider }) => decider && decider.Kind !== 'Operator')
      .map((approval) => approval.Call.Id),
  );
}
