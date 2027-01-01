import { randomId } from '../id.ts';
import { clientTimeZone, inputDraft, sameSkill } from '../features/conversation/skills.ts';
import { Failure, validate } from '../protocol.ts';
import type { RunRequest, RunView, SessionInputRequest, SessionCronRequest } from '@armillary/protocol';
export interface CronPending {
  SchemaVersion: 1;
  Scope: string;
  Session: string;
  Key: string;
  Request: SessionCronRequest;
  Attempts: number;
}
export interface InputPending {
  SchemaVersion: 1;
  Scope: string;
  Session: string;
  Key: string;
  Request: SessionInputRequest;
  Attempts: number;
}
export interface StoragePort {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}
export interface Pending {
  schemaVersion: 1;
  scope: string;
  session: string;
  key: string;
  request: RunRequest;
  attempts: number;
}
export type Exclusive = <T>(key: string, operation: () => Promise<T>) => Promise<T>;
export const browserExclusive: Exclusive = async (key, operation) => {
  if (!navigator.locks) throw new Failure('Submission.Lock', 'This browser needs Web Locks for coordinated submission');
  return navigator.locks.request(key, { mode: 'exclusive', ifAvailable: true }, async (lock) => {
    if (!lock) throw new Failure('Submission.Busy', 'Another tab is submitting to this session');
    return operation();
  });
};
// Wire object field order is not identity; Rust serializes map keys in sorted order.
function sameJson(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object' || Array.isArray(a) !== Array.isArray(b)) return false;
  const left = a as Record<string, unknown>,
    right = b as Record<string, unknown>,
    keys = Object.keys(left);
  return (
    keys.length === Object.keys(right).length &&
    keys.every((key) => Object.hasOwn(right, key) && sameJson(left[key], right[key]))
  );
}
function stateError(error: unknown): Failure {
  return error instanceof Failure
    ? error
    : new Failure('Submission.Storage', 'Client state could not be read or written');
}
export class ClientState {
  private storage: StoragePort;
  readonly scope: string;
  private tab: string;
  constructor(storage: StoragePort, scope: string, tab: string) {
    this.storage = storage;
    this.scope = scope;
    this.tab = tab;
  }
  key(kind: string, session: string): string {
    return `Armillary.${kind}.${JSON.stringify([this.scope, session])}`;
  }
  private read(key: string): unknown {
    try {
      const raw = this.storage.getItem(key);
      return raw === null ? null : JSON.parse(raw);
    } catch (error) {
      throw stateError(error);
    }
  }
  private write(key: string, value: unknown): void {
    try {
      this.storage.setItem(key, JSON.stringify(value));
    } catch (error) {
      throw stateError(error);
    }
  }
  pending(session: string): Pending | null {
    const raw = this.read(this.key('pending', session));
    if (raw === null) return null;
    const p = raw as Partial<Pending>;
    if (
      !p ||
      p.schemaVersion !== 1 ||
      p.scope !== this.scope ||
      p.session !== session ||
      typeof p.key !== 'string' ||
      !/^[!-~]{1,128}$/.test(p.key) ||
      typeof p.attempts !== 'number' ||
      !Number.isSafeInteger(p.attempts) ||
      p.attempts < 0
    )
      throw new Failure('Submission.Storage', 'Invalid pending identity');
    try {
      validate('RunRequest', p.request);
    } catch {
      throw new Failure('Submission.Storage', 'Invalid stored request');
    }
    return p as Pending;
  }
  save(pending: Pending): void {
    this.write(this.key('pending', pending.session), pending);
  }
  clear(session: string): void {
    try {
      this.storage.removeItem(this.key('pending', session));
    } catch (error) {
      throw stateError(error);
    }
  }
  inputPending(session: string): InputPending | null {
    const raw = this.read(this.key('input-pending', session));
    if (raw === null) return null;
    const p = raw as Partial<InputPending>;
    if (
      !p ||
      p.SchemaVersion !== 1 ||
      p.Scope !== this.scope ||
      p.Session !== session ||
      typeof p.Key !== 'string' ||
      !/^[!-~]{1,128}$/.test(p.Key) ||
      typeof p.Attempts !== 'number' ||
      !Number.isSafeInteger(p.Attempts) ||
      p.Attempts < 0
    )
      throw new Failure('Submission.Storage', 'Invalid queued intent');
    validate('SessionInputRequest', p.Request);
    return p as InputPending;
  }
  saveInput(p: InputPending): void {
    this.write(this.key('input-pending', p.Session), p);
  }
  clearInput(session: string): void {
    try {
      this.storage.removeItem(this.key('input-pending', session));
    } catch (e) {
      throw stateError(e);
    }
  }
  cronPending(session: string): CronPending | null {
    const raw = this.read(this.key('cron-pending', session));
    if (raw === null) return null;
    const p = raw as Partial<CronPending>;
    if (
      !p ||
      p.SchemaVersion !== 1 ||
      p.Scope !== this.scope ||
      p.Session !== session ||
      typeof p.Key !== 'string' ||
      !/^[!-~]{1,128}$/.test(p.Key) ||
      typeof p.Attempts !== 'number' ||
      !Number.isSafeInteger(p.Attempts) ||
      p.Attempts < 0
    )
      throw new Failure('Submission.Storage', 'Invalid Cron intent');
    validate('SessionCronRequest', p.Request);
    return p as CronPending;
  }
  saveCron(p: CronPending): void {
    this.write(this.key('cron-pending', p.Session), p);
  }
  clearCron(session: string): void {
    try {
      this.storage.removeItem(this.key('cron-pending', session));
    } catch (e) {
      throw stateError(e);
    }
  }
  cronDraft(session: string): unknown {
    return this.read(this.key(`cron-draft.${this.tab}`, session));
  }
  setCronDraft(session: string, value: unknown): void {
    this.write(this.key(`cron-draft.${this.tab}`, session), value);
  }
  withdrawals(session: string): string[] {
    const value = this.read(this.key(`input-withdraw.${this.tab}`, session));
    if (value === null) return [];
    if (!Array.isArray(value) || value.some((v) => typeof v !== 'string'))
      throw new Failure('Submission.Storage', 'Invalid withdrawal intent');
    return value;
  }
  saveWithdrawal(session: string, id: string): void {
    const ids = this.withdrawals(session);
    if (!ids.includes(id)) this.write(this.key(`input-withdraw.${this.tab}`, session), [...ids, id]);
  }
  clearWithdrawal(session: string, id: string): void {
    this.write(
      this.key(`input-withdraw.${this.tab}`, session),
      this.withdrawals(session).filter((v) => v !== id),
    );
  }
  private draftRecord(session: string): { text: string; restored: string[] } {
    const value = this.read(this.key(`draft.${this.tab}`, session));
    if (value === null) return { text: '', restored: [] };
    if (typeof value === 'string') return { text: value, restored: [] };
    const d = value as { text?: unknown; restored?: unknown };
    if (!d || typeof d.text !== 'string' || !Array.isArray(d.restored) || d.restored.some((v) => typeof v !== 'string'))
      throw new Failure('Submission.Storage', 'Invalid draft');
    return { text: d.text, restored: d.restored as string[] };
  }
  draft(session: string): string {
    return this.draftRecord(session).text;
  }
  setDraft(session: string, text: string): void {
    this.write(this.key(`draft.${this.tab}`, session), { ...this.draftRecord(session), text });
  }
  restoreInput(session: string, id: string, text: string): void {
    const draft = this.draftRecord(session);
    if (draft.restored.includes(id)) return;
    this.write(this.key(`draft.${this.tab}`, session), {
      text: [text, draft.text].filter(Boolean).join('\n'),
      restored: [...draft.restored, id],
    });
  }
}
export class Submissions {
  private state: ClientState;
  private exclusive: Exclusive;
  private request: (session: string, pending: Pending) => Promise<unknown>;
  constructor(
    state: ClientState,
    exclusive: Exclusive,
    request: (session: string, pending: Pending) => Promise<unknown>,
  ) {
    this.state = state;
    this.exclusive = exclusive;
    this.request = request;
  }
  async send(session: string, body?: RunRequest, explicitKey?: string): Promise<{ run: RunView; input: string }> {
    return this.exclusive(this.state.key('send-lock', session), async () => {
      let pending = this.state.pending(session);
      if (
        explicitKey !== undefined &&
        (!explicitKey.length || explicitKey.length > 128 || !/^[!-~]+$/.test(explicitKey))
      )
        throw new Failure('Argument.Key', 'Invalid submission key');
      if (pending && explicitKey !== undefined && pending.key !== explicitKey)
        throw new Failure('Submission.Pending', 'Another submission is already pending');
      if (
        pending &&
        body &&
        (pending.request.Input !== body.Input ||
          pending.request.AttemptOf !== body.AttemptOf ||
          !sameSkill(pending.request.Skill, body.Skill) ||
          !sameJson(pending.request.Workflow, body.Workflow) ||
          !sameJson(pending.request.Compaction, body.Compaction) ||
          !sameJson(pending.request.Controls, body.Controls))
      )
        throw new Failure('Submission.Pending', 'Retry the original submission before sending edited input');
      if (!pending) {
        if (!body) throw new Failure('Submission.Empty', 'No uncertain submission');
        body = { ...body, ...clientTimeZone() };
        validate('RunRequest', body);
        pending = {
          schemaVersion: 1,
          scope: this.state.scope,
          session,
          key: explicitKey ?? randomId(),
          request: structuredClone(body),
          attempts: 0,
        };
      }
      pending.attempts++;
      if (!Number.isSafeInteger(pending.attempts)) throw new Failure('Submission.Storage', 'Submission attempt limit');
      this.state.save(pending); // Before any transport request.
      let receipt: unknown;
      try {
        receipt = await this.request(session, pending);
      } catch (error) {
        // A rejection of a retry cannot disprove acceptance of an earlier attempt.
        if (error instanceof Failure && error.rejected && pending.attempts === 1) this.state.clear(session);
        throw error;
      }
      validate('RunView', receipt);
      const run = receipt as RunView;
      if (
        run.SessionId !== session ||
        !sameSkill(run.Skill, pending.request.Skill) ||
        !sameJson(run.Compaction, pending.request.Compaction) ||
        !sameJson(run.Workflow, pending.request.Workflow) ||
        !sameJson(run.Controls, pending.request.Controls)
      )
        throw new Failure('Protocol.Identity', 'Receipt belongs to another session');
      this.state.clear(session);
      if (
        this.state.draft(session) ===
        (pending.request.Compaction
          ? '/compact' + (pending.request.Compaction.Instructions ? ' ' + pending.request.Compaction.Instructions : '')
          : inputDraft(pending.request.Input, pending.request.Skill))
      )
        this.state.setDraft(session, '');
      return { run, input: pending.request.Input };
    });
  }
}
let tabIdentity: Promise<string> | undefined;
export function browserTabId(): Promise<string> {
  tabIdentity ??= new Promise((resolve, reject) => {
    const claim = () => {
      try {
        const saved = sessionStorage.getItem('armillary.tab') ?? randomId();
        if (!navigator.locks) {
          sessionStorage.setItem('armillary.tab', saved);
          resolve(saved);
          return;
        }
        void navigator.locks
          .request(`armillary.tab.${saved}`, { ifAvailable: true }, async (lock) => {
            if (!lock) {
              sessionStorage.setItem('armillary.tab', randomId());
              claim();
              return;
            }
            sessionStorage.setItem('armillary.tab', saved);
            resolve(saved);
            await new Promise<void>((release) => window.addEventListener('pagehide', () => release(), { once: true }));
          })
          .catch(reject);
      } catch {
        reject(new Failure('Submission.Storage', 'Tab identity storage is unavailable'));
      }
    };
    claim();
  });
  return tabIdentity;
}
