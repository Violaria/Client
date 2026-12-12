import type {
  ApprovalMode,
  ApprovalView,
  SessionApprovalMode,
  SessionMessageMode,
  SessionView,
} from '@armillary/protocol';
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

/** The name of each choice about messages from other Sessions. */
export const messageModeName = {
  Wake: 'sessionMessagesWake',
  Hold: 'sessionMessagesHold',
  Off: 'sessionMessagesOff',
} as const satisfies Record<SessionMessageMode, string>;

/** Sets what the Session does with messages from other Sessions. */
export async function setMessageMode(api: Api, session: string, mode: SessionMessageMode): Promise<SessionView> {
  const value = await api.request(route('SetSessionMessages', { SessionId: session }), { Mode: mode });
  validate('SessionView', value);
  return value as SessionView;
}

/** The calls no person approved. */
export function automaticCalls(approvals: readonly ApprovalView[]): ReadonlySet<string> {
  return new Set(
    approvals
      .filter(({ Decider: decider }) => decider && decider.Kind !== 'Operator')
      .map((approval) => approval.Call.Id),
  );
}
