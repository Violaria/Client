import { randomId } from '../../id.ts';
import type { SessionCronRequest, SessionCronView } from '@armillary/protocol';
import { ClientState } from '../../app/state.ts';
import type { Exclusive, CronPending } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';
import { equal } from '../configuration/editor.ts';
export interface Form {
  cron: string;
  prompt: string;
  timezone: string;
  recurring: boolean;
  durable: boolean;
  fold: 'first' | 'second' | 'both';
  expiry: string;
}
export function blank(): Form {
  return { cron: '* * * * *', prompt: '', timezone: 'UTC', recurring: true, durable: false, fold: 'first', expiry: '' };
}
export function stored(value: unknown): Form {
  if (value === null) return blank();
  const f = value as Form;
  if (
    !f ||
    Object.keys(f).length !== 7 ||
    Object.entries(blank()).some(([k, v]) => typeof f[k as keyof Form] !== typeof v) ||
    !['first', 'second', 'both'].includes(f.fold)
  )
    throw new Failure('submission.storage', 'Invalid schedule draft');
  return f;
}
export function request(f: Form): SessionCronRequest {
  const result: SessionCronRequest = {
    cron: f.cron,
    prompt: f.prompt,
    timezone: f.timezone,
    recurring: f.recurring,
    durable: f.durable,
    fold: f.fold,
  };
  if (f.expiry !== '') {
    if (!/^(0|[1-9][0-9]*)$/.test(f.expiry) || !Number.isSafeInteger(Number(f.expiry)))
      throw new Failure('cron.expiry', 'Invalid expiry');
    result.expiresAtUnixMs = Number(f.expiry);
  }
  validate('SessionCronRequest', result);
  return result;
}
export function receipt(value: unknown, session: string, id?: string): SessionCronView {
  validate('SessionCronView', value);
  const v = value as SessionCronView;
  if (v.sessionId !== session || (id && v.id !== id))
    throw new Failure('protocol.identity', 'Schedule belongs to another owner');
  return v;
}
export class CronSubmissions {
  private state: ClientState;
  private exclusive: Exclusive;
  private request: (session: string, p: CronPending) => Promise<unknown>;
  constructor(
    state: ClientState,
    exclusive: Exclusive,
    request: (session: string, p: CronPending) => Promise<unknown>,
  ) {
    this.state = state;
    this.exclusive = exclusive;
    this.request = request;
  }
  async send(session: string, body?: SessionCronRequest): Promise<SessionCronView> {
    return this.exclusive(this.state.key('cron-send-lock', session), async () => {
      let p = this.state.cronPending(session);
      if (p && body && !equal(p.request, body))
        throw new Failure('submission.pending', 'Retry original schedule request');
      if (!p) {
        if (!body) throw new Failure('submission.empty', 'No schedule submission');
        validate('SessionCronRequest', body);
        p = {
          schemaVersion: 1,
          scope: this.state.scope,
          session,
          key: randomId(),
          request: structuredClone(body),
          attempts: 0,
        };
      }
      p.attempts++;
      if (!Number.isSafeInteger(p.attempts)) throw new Failure('submission.storage', 'Attempt limit');
      this.state.saveCron(p);
      let value: unknown;
      try {
        value = await this.request(session, p);
      } catch (e) {
        if (e instanceof Failure && e.rejected && p.attempts === 1) this.state.clearCron(session);
        throw e;
      }
      const v = receipt(value, session);
      if (!equal(v.request, p.request)) throw new Failure('protocol.identity', 'Schedule receipt differs from request');
      this.state.clearCron(session);
      return v;
    });
  }
}
