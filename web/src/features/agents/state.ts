import { sha256, canonical } from '../../digest.ts';
export { sha256 } from '../../digest.ts';
import type {
  AgentStartRequest,
  AgentContinueRequest,
  AgentMessageRequest,
  AgentReconcileRequest,
  AgentAcceptance,
  AgentExecution,
  AgentView,
  AgentInboxMessage,
} from '@armillary/protocol';
import type { StoragePort, Exclusive } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';
import { route, contract } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import { equal } from '../configuration/editor.ts';
export type Mutation =
  | { operation: 'start'; request: AgentStartRequest }
  | { operation: 'continue'; agent: string; request: AgentContinueRequest }
  | { operation: 'send'; agent: string; request: AgentMessageRequest }
  | { operation: 'stop'; agent: string }
  | { operation: 'recover'; agent: string; execution: string }
  | { operation: 'reconcile'; agent: string; execution: string; request: AgentReconcileRequest };
export interface Pending {
  schemaVersion: 1;
  scope: string;
  session: string;
  key: string;
  request: Mutation;
  attempts: number;
}
// Agent mutation to the operation that performs it.
const operations = {
  start: 'StartAgent',
  continue: 'ContinueAgent',
  send: 'SendAgentMessage',
  stop: 'StopAgent',
  recover: 'RecoverAgent',
  reconcile: 'ReconcileAgent',
} as const;
export function mutation(value: unknown): Mutation {
  if (!value || typeof value !== 'object') throw new Failure('Agent.Invalid', 'Invalid Agent operation');
  const v = value as Mutation;
  const allowed =
    v.operation === 'start'
      ? ['operation', 'request']
      : v.operation === 'recover'
        ? ['operation', 'agent', 'execution']
        : v.operation === 'stop'
          ? ['operation', 'agent']
          : v.operation === 'reconcile'
            ? ['operation', 'agent', 'execution', 'request']
            : ['operation', 'agent', 'request'];
  if (Object.keys(v).some((k) => !allowed.includes(k)))
    throw new Failure('Agent.Invalid', 'Unknown Agent operation field');
  if (!['start', 'continue', 'send', 'stop', 'recover', 'reconcile'].includes(v.operation))
    throw new Failure('Agent.Invalid', 'Unknown Agent operation');
  if (v.operation !== 'start' && (typeof v.agent !== 'string' || !v.agent || v.agent.length > 128))
    throw new Failure('Agent.Invalid', 'Invalid Agent identity');
  if (
    (v.operation === 'recover' || v.operation === 'reconcile') &&
    (typeof v.execution !== 'string' || !v.execution || v.execution.length > 128)
  )
    throw new Failure('Agent.Invalid', 'Invalid execution identity');
  const request = contract(operations[v.operation]).request;
  if (request) validate(request, (v as { request: unknown }).request);
  return v;
}
/** The request that performs a mutation in a Session. The target names the receipt type in `response`. */
export function mutationRoute(session: string, change: Mutation): { target: Route; body?: unknown } {
  mutation(change);
  switch (change.operation) {
    case 'start':
      return { target: route(operations[change.operation], { SessionId: session }), body: change.request };
    case 'continue':
    case 'send':
      return {
        target: route(operations[change.operation], { SessionId: session, AgentId: change.agent }),
        body: change.request,
      };
    case 'stop':
      return { target: route(operations[change.operation], { SessionId: session, AgentId: change.agent }) };
    case 'recover':
      return {
        target: route(operations[change.operation], {
          SessionId: session,
          AgentId: change.agent,
          ExecutionId: change.execution,
        }),
      };
    case 'reconcile':
      return {
        target: route(operations[change.operation], {
          SessionId: session,
          AgentId: change.agent,
          ExecutionId: change.execution,
        }),
        body: change.request,
      };
  }
}
// The Host identifies an acceptance by the SHA-256 of its operation over recursively sorted JSON. This
// implementation also works on offline HTTP LAN origins without SubtleCrypto.
export function requestDigest(m: Mutation): string {
  if (m.operation !== 'start' && m.operation !== 'continue')
    throw new Failure('Agent.Invalid', 'Only acceptance has a request digest');
  const intent =
    m.operation === 'start'
      ? { Operation: 'Start', Request: m.request }
      : { Operation: 'Continue', Agent: m.agent, Request: m.request };
  return sha256(JSON.stringify(canonical(intent)));
}
export function receipt(m: Mutation, value: unknown, session: string): void {
  validate(contract(operations[m.operation]).response!, value);
  if (m.operation === 'start' || m.operation === 'continue') {
    const v = value as AgentAcceptance;
    if (v.RequestDigest !== requestDigest(m) || (m.operation === 'continue' && v.AgentId !== m.agent))
      throw new Failure('Protocol.Identity', 'Agent acceptance differs from original intent');
  } else if (m.operation === 'stop') {
    const v = value as AgentView;
    if (
      v.Identity.SessionId !== session ||
      v.Identity.Id !== m.agent ||
      (v.Execution && (v.Execution.SessionId !== session || v.Execution.AgentId !== m.agent))
    )
      throw new Failure('Protocol.Identity', 'Agent stop response belongs to another owner');
  } else {
    const v = value as AgentInboxMessage | AgentExecution;
    if (
      v.SessionId !== session ||
      v.AgentId !== m.agent ||
      (m.operation === 'send' ? (v as AgentInboxMessage).Input !== m.request.Input : v.Id !== m.execution)
    )
      throw new Failure('Protocol.Identity', 'Agent response belongs to another request');
  }
}
export class AgentState {
  private storage: StoragePort;
  readonly scope: string;
  private tab: string;
  constructor(storage: StoragePort, scope: string, tab: string) {
    this.storage = storage;
    this.scope = scope;
    this.tab = tab;
  }
  key(session: string, kind = 'Pending') {
    return `Armillary.agent-${kind}.${JSON.stringify([this.scope, session])}`;
  }
  private read(key: string): unknown {
    try {
      const raw = this.storage.getItem(key);
      return raw === null ? null : JSON.parse(raw);
    } catch {
      throw new Failure('Submission.Storage', 'Agent state is unreadable');
    }
  }
  private write(key: string, value: unknown) {
    try {
      this.storage.setItem(key, JSON.stringify(value));
    } catch {
      throw new Failure('Submission.Storage', 'Agent state could not be saved');
    }
  }
  pending(session: string): Pending | null {
    const raw = this.read(this.key(session));
    if (raw === null) return null;
    const p = raw as Pending;
    if (
      !p ||
      p.schemaVersion !== 1 ||
      p.scope !== this.scope ||
      p.session !== session ||
      typeof p.key !== 'string' ||
      !/^[!-~]{1,128}$/.test(p.key) ||
      !Number.isSafeInteger(p.attempts) ||
      p.attempts < 0
    )
      throw new Failure('Submission.Storage', 'Invalid Agent intent');
    mutation(p.request);
    return p;
  }
  save(p: Pending) {
    this.write(this.key(p.session), p);
  }
  clear(session: string) {
    try {
      this.storage.removeItem(this.key(session));
    } catch {
      throw new Failure('Submission.Storage', 'Agent receipt could not be saved');
    }
  }
  draft(session: string): unknown {
    return this.read(this.key(session, `draft.${this.tab}`));
  }
  saveDraft(session: string, value: unknown) {
    this.write(this.key(session, `draft.${this.tab}`), value);
  }
}
export class AgentSubmissions {
  private state: AgentState;
  private exclusive: Exclusive;
  private request: (session: string, p: Pending) => Promise<unknown>;
  constructor(state: AgentState, exclusive: Exclusive, request: (session: string, p: Pending) => Promise<unknown>) {
    this.state = state;
    this.exclusive = exclusive;
    this.request = request;
  }
  async send(session: string, body?: Mutation): Promise<unknown> {
    return this.exclusive(this.state.key(session, 'lock'), async () => {
      let p = this.state.pending(session);
      if (p && body && !equal(p.request, body))
        throw new Failure('Submission.Pending', 'Retry the original Agent operation');
      if (!p) {
        if (!body) throw new Failure('Submission.Empty', 'No Agent submission');
        mutation(body);
        const bytes = crypto.getRandomValues(new Uint8Array(16));
        p = {
          schemaVersion: 1,
          scope: this.state.scope,
          session,
          key: Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join(''),
          request: structuredClone(body),
          attempts: 0,
        };
      }
      p.attempts++;
      if (!Number.isSafeInteger(p.attempts)) throw new Failure('Submission.Storage', 'Attempt limit');
      this.state.save(p);
      let value: unknown;
      try {
        value = await this.request(session, p);
      } catch (e) {
        if (e instanceof Failure && e.rejected && p.attempts === 1) this.state.clear(session);
        throw e;
      }
      receipt(p.request, value, session);
      this.state.clear(session);
      return value;
    });
  }
}
