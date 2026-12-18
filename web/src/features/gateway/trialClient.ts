/** Capability trials: one call of a published binding in an active session the caller can reach. */
import type { CapabilityTrialResult, SessionView } from '@armillary/protocol';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import { REQUEST_TIMEOUT_MS, type Api } from '../../api.ts';
import type { Bound } from '../configuration/roster.ts';
import { operationId } from './client.ts';

export async function trialSessions(api: Api) {
  const sessions = (await api.request(route('ListSessions'))) as SessionView[];
  return sessions.filter((s) => s.State === 'Active' && !s.Archived);
}

/** How long a trial may take: the binding's deadline with a margin for the response. */
function wait(item: Bound) {
  const seconds = Number((item.body as { TimeoutSeconds?: number }).TimeoutSeconds);
  return Number.isFinite(seconds) && seconds > 0 ? seconds * 1000 + 15000 : REQUEST_TIMEOUT_MS;
}

/** Calls `item` once with `Input` in `SessionId`; the result's data matches the capability's output schema. */
export async function trial(api: Api, SessionId: string, item: Bound, Input: unknown): Promise<CapabilityTrialResult> {
  const result = (await api.request(
    route('TrialCapability', { SessionId }),
    { Binding: { Id: item.Id, Revision: item.Revision }, Input, OperationId: operationId() },
    {},
    { wait: wait(item) },
  )) as CapabilityTrialResult;
  validate('CapabilityTrialResult', result);
  return result;
}
