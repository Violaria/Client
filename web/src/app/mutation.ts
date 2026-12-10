import type { StoragePort, Exclusive } from './state.ts';
import { Failure } from '../protocol.ts';
import { randomId } from '../id.ts';
import { equal } from '../features/configuration/editor.ts';

export interface MutationPending<M> {
  version: 1;
  scope: string;
  session: string;
  key: string;
  attempts: number;
  mutation: M;
}
interface Adapter<M> {
  namespace: string;
  mutation: (value: unknown) => M;
  receipt: (mutation: M, value: unknown, session: string) => void | Promise<void>;
  request: (pending: MutationPending<M>) => Promise<unknown>;
  retainRejected?: boolean;
  pendingBytes?: number;
}
/** Persist before dispatch; only the adapter's receipt can discharge uncertain intent. */
export class MutationSubmissions<M> {
  private storage: StoragePort;
  private scope: string;
  private exclusive: Exclusive;
  private adapter: Adapter<M>;
  constructor(storage: StoragePort, scope: string, exclusive: Exclusive, adapter: Adapter<M>) {
    this.storage = storage;
    this.scope = scope;
    this.exclusive = exclusive;
    this.adapter = adapter;
  }
  key(session: string) {
    return `armillary.v1.${this.adapter.namespace}-pending.${JSON.stringify([this.scope, session])}`;
  }
  pending(session: string): MutationPending<M> | null {
    try {
      const raw = this.storage.getItem(this.key(session));
      if (raw === null) return null;
      if (
        this.adapter.pendingBytes !== undefined &&
        (raw.length > this.adapter.pendingBytes || new TextEncoder().encode(raw).length > this.adapter.pendingBytes)
      )
        throw Error('Intent exceeds its byte limit');
      const p = JSON.parse(raw) as MutationPending<M>;
      if (
        !p ||
        p.version !== 1 ||
        p.scope !== this.scope ||
        p.session !== session ||
        typeof p.key !== 'string' ||
        !/^[!-~]{1,128}$/.test(p.key) ||
        !Number.isSafeInteger(p.attempts) ||
        p.attempts < 1
      )
        throw Error('Invalid intent');
      this.adapter.mutation(p.mutation);
      return p;
    } catch {
      throw new Failure('submission.storage', 'Intent is unreadable');
    }
  }
  private save(p: MutationPending<M>) {
    try {
      const raw = JSON.stringify(p);
      if (this.adapter.pendingBytes !== undefined && new TextEncoder().encode(raw).length > this.adapter.pendingBytes)
        throw Error('Intent exceeds its byte limit');
      this.storage.setItem(this.key(p.session), raw);
    } catch {
      throw new Failure('submission.storage', 'Intent could not be saved');
    }
  }
  private clear(session: string) {
    try {
      this.storage.removeItem(this.key(session));
    } catch {
      throw new Failure('submission.storage', 'Receipt could not be saved');
    }
  }
  async send(session: string, next?: M): Promise<void> {
    return this.exclusive(this.key(session), async () => {
      let p = this.pending(session);
      if (p && next && (this.adapter.retainRejected || !equal(p.mutation, this.adapter.mutation(next))))
        throw new Failure('submission.pending', 'Retry the original operation');
      if (!p) {
        if (!next) throw new Failure('submission.empty', 'No pending operation');
        p = {
          version: 1,
          scope: this.scope,
          session,
          key: randomId(),
          attempts: 0,
          mutation: structuredClone(this.adapter.mutation(next)),
        };
      }
      p.attempts++;
      if (!Number.isSafeInteger(p.attempts)) throw new Failure('submission.storage', 'Retry count overflow');
      this.save(p);
      let value: unknown;
      try {
        value = await this.adapter.request(p);
      } catch (error) {
        if (!this.adapter.retainRejected && error instanceof Failure && error.rejected && p.attempts === 1)
          this.clear(session);
        throw error;
      }
      await this.adapter.receipt(p.mutation, value, session);
      this.clear(session);
    });
  }
}
