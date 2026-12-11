import { randomId } from '../../id.ts';
import type { SessionCronRequest, SessionCronView } from '@armillary/protocol';
import { formatDate } from '../../l10n.ts';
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
  fold: 'First' | 'Second' | 'Both';
  expiry: string;
}
export function blank(): Form {
  const { timeZone: timezone } = Intl.DateTimeFormat().resolvedOptions();
  return { cron: '0 9 * * *', prompt: '', timezone, recurring: true, durable: false, fold: 'First', expiry: '' };
}
/** The expiry of a draft as it is typed: an instant, `0` for none, empty for the default. */
export function expiryText(milliseconds: string): string {
  return /^[1-9][0-9]*$/.test(milliseconds) ? formatDate(Number(milliseconds)) : milliseconds;
}
/** The milliseconds a typed expiry names; undefined when it names no instant. */
export function expiryInstant(text: string): string | undefined {
  const value = text.trim();
  if (value === '' || value === '0') return value;
  const parts = /^(\d{4}-\d{2}-\d{2})[ T](\d{2}:\d{2})(?: ?UTC)?$/.exec(value);
  const instant = parts ? Date.parse(`${parts[1]}T${parts[2]}Z`) : NaN;
  return Number.isNaN(instant) ? undefined : String(instant);
}
export function stored(value: unknown): Form {
  if (value === null) return blank();
  const f = value as Form;
  if (
    !f ||
    Object.keys(f).length !== 7 ||
    Object.entries(blank()).some(([k, v]) => typeof f[k as keyof Form] !== typeof v) ||
    !['First', 'Second', 'Both'].includes(f.fold)
  )
    throw new Failure('Submission.Storage', 'Invalid schedule draft');
  return f;
}
export function request(f: Form): SessionCronRequest {
  const result: SessionCronRequest = {
    Cron: f.cron,
    Prompt: f.prompt,
    Timezone: f.timezone,
    Recurring: f.recurring,
    Durable: f.durable,
    Fold: f.fold,
  };
  if (f.expiry !== '') {
    if (!/^(0|[1-9][0-9]*)$/.test(f.expiry) || !Number.isSafeInteger(Number(f.expiry)))
      throw new Failure('Cron.Expiry', 'Invalid expiry');
    result.ExpiresAtUnixMs = Number(f.expiry);
  }
  validate('SessionCronRequest', result);
  return result;
}
export function receipt(value: unknown, session: string, id?: string): SessionCronView {
  validate('SessionCronView', value);
  const v = value as SessionCronView;
  if (v.SessionId !== session || (id && v.Id !== id))
    throw new Failure('Protocol.Identity', 'Schedule belongs to another owner');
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
      if (p && body && !equal(p.Request, body))
        throw new Failure('Submission.Pending', 'Retry original schedule request');
      if (!p) {
        if (!body) throw new Failure('Submission.Empty', 'No schedule submission');
        validate('SessionCronRequest', body);
        p = {
          SchemaVersion: 1,
          Scope: this.state.scope,
          Session: session,
          Key: randomId(),
          Request: structuredClone(body),
          Attempts: 0,
        };
      }
      p.Attempts++;
      if (!Number.isSafeInteger(p.Attempts)) throw new Failure('Submission.Storage', 'Attempt limit');
      this.state.saveCron(p);
      let value: unknown;
      try {
        value = await this.request(session, p);
      } catch (e) {
        if (e instanceof Failure && e.rejected && p.Attempts === 1) this.state.clearCron(session);
        throw e;
      }
      const v = receipt(value, session);
      if (!equal(v.Request, p.Request)) throw new Failure('Protocol.Identity', 'Schedule receipt differs from request');
      this.state.clearCron(session);
      return v;
    });
  }
}
