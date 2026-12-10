import type { ApprovalMode, ApprovalView, SessionApprovalMode } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** Sets the Session's approval mode; `approveAll` also approves the waiting requests. */
export async function setApprovalMode(api: Api, session: string, mode: ApprovalMode): Promise<SessionApprovalMode> {
  const value = await api.request(route('setApprovalMode', { sessionId: session }), { mode });
  validate('SessionApprovalMode', value);
  return value as SessionApprovalMode;
}

/** The calls the Session's approval mode or a permission rule approved. */
export function automaticCalls(approvals: readonly ApprovalView[]): ReadonlySet<string> {
  return new Set(
    approvals
      .filter(({ decider }) => decider?.kind === 'approvalMode' || decider?.kind === 'permissionRule')
      .map((approval) => approval.call.id),
  );
}
