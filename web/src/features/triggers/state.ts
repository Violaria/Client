import { ProtocolLimits } from '@armillary/protocol';
import type { TriggerDefinition, TriggerView } from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import { equal, parse } from '../configuration/editor.ts';
export interface Form {
  id: string;
  revision: string;
  expected: string;
  recipe: string;
  recipeRevision: string;
  workspace: string;
  schedule: 'cron' | 'event';
  expression: string;
  timezone: string;
  fold: string;
  recurring: boolean;
  missed: string;
  grace: string;
  jitter: string;
  name: string;
  schema: string;
  action: 'prompt' | 'workflow';
  input: string;
  workflow: string;
  workflowInput: string;
  eventPayload: boolean;
  overlap: string;
  expiration: string;
}
export function blank(): Form {
  return {
    id: '',
    revision: '1',
    expected: '0',
    recipe: '',
    recipeRevision: '1',
    workspace: '',
    schedule: 'cron',
    expression: '0 * * * *',
    timezone: 'UTC',
    fold: 'first',
    recurring: true,
    missed: 'review',
    grace: '60',
    jitter: '0',
    name: 'ready',
    schema: '{}',
    action: 'prompt',
    input: '',
    workflow: '',
    workflowInput: '{}',
    eventPayload: false,
    overlap: 'defer',
    expiration: '0',
  };
}
export function form(view: TriggerView): Form {
  const d = view.definition,
    s = d.schedule,
    a = d.action;
  return {
    ...blank(),
    id: d.id,
    revision: String(d.revision + 1),
    expected: String(view.version),
    recipe: d.recipe.id,
    recipeRevision: String(d.recipe.revision),
    workspace: d.workspaceId,
    schedule: s.kind,
    ...(s.kind === 'cron'
      ? {
          expression: s.expression,
          timezone: s.timezone,
          fold: s.fold,
          recurring: s.recurring,
          missed: s.missedPolicy,
          grace: String(s.graceSeconds),
          jitter: String(s.jitterSeconds),
        }
      : { name: s.name, schema: JSON.stringify(s.payloadSchema, null, 2) }),
    action: a.kind,
    ...(a.kind === 'prompt'
      ? { input: a.input }
      : { workflow: a.workflow, workflowInput: JSON.stringify(a.input, null, 2) }),
    eventPayload: a.eventPayload,
    overlap: d.overlap,
    expiration: String(d.expiresAtUnixMs),
  };
}
/** The `datetime-local` text of an expiry in the browser's time zone, or empty for 0, which never expires. */
export function expiryInput(expiration: string): string {
  const ms = Number(expiration);
  if (!ms || !Number.isSafeInteger(ms)) return '';
  const date = new Date(ms);
  const pad = (part: number, width = 2) => String(part).padStart(width, '0');
  return `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
/** The Unix milliseconds of a `datetime-local` text in the browser's time zone. Empty or unreadable text gives 0. */
export function expiryValue(text: string): string {
  const ms = text ? new Date(text).getTime() : 0;
  return String(Number.isSafeInteger(ms) ? ms : 0);
}
export function number(value: string): number {
  if (!/^(0|[1-9][0-9]*)$/.test(value) || !Number.isSafeInteger(Number(value)))
    throw new Failure('trigger.invalid', 'Expected a nonnegative safe integer');
  return Number(value);
}
export function definition(f: Form): TriggerDefinition {
  const value = {
    id: f.id,
    revision: number(f.revision),
    recipe: { id: f.recipe, revision: number(f.recipeRevision) },
    workspaceId: f.workspace,
    schedule:
      f.schedule === 'cron'
        ? {
            kind: 'cron',
            expression: f.expression,
            timezone: f.timezone,
            fold: f.fold,
            gap: 'skip',
            recurring: f.recurring,
            missedPolicy: f.missed,
            graceSeconds: number(f.grace),
            jitterSeconds: number(f.jitter),
          }
        : { kind: 'event', name: f.name, payloadSchema: parse(f.schema) },
    action:
      f.action === 'prompt'
        ? { kind: 'prompt', input: f.input, eventPayload: f.eventPayload }
        : { kind: 'workflow', workflow: f.workflow, input: parse(f.workflowInput), eventPayload: f.eventPayload },
    overlap: f.overlap,
    expiresAtUnixMs: number(f.expiration),
  };
  validate('TriggerDefinition', value);
  return value as TriggerDefinition;
}
/** A trigger mutation: the operation that performs it, the identities in its path, and its request body. */
export type Intent =
  | { operation: 'publishTrigger'; body: unknown }
  | { operation: 'setTriggerState'; triggerId: string; body: unknown }
  | { operation: 'deliverTriggerEvent'; triggerId: string; body: unknown }
  | { operation: 'decideTriggerFire'; triggerId: string; fireId: string; body: unknown };
export type Pending = Intent & { attempts: number };
const identifier = /^[A-Za-z0-9_-]+$/;
/** The request target of an intent. It names the body type in `request` and the receipt type in `response`. */
function target(intent: Intent): Route {
  switch (intent.operation) {
    case 'publishTrigger':
      return route(intent.operation);
    case 'setTriggerState':
    case 'deliverTriggerEvent':
      return route(intent.operation, { triggerId: intent.triggerId });
    case 'decideTriggerFire':
      return route(intent.operation, { triggerId: intent.triggerId, fireId: intent.fireId });
  }
}
/** A pending intent read back from storage names a trigger operation, exactly the identities of its path, and a body of its request type. */
function checkStored(pending: Pending) {
  if (!['publishTrigger', 'setTriggerState', 'deliverTriggerEvent', 'decideTriggerFire'].includes(pending.operation))
    throw Error('Invalid pending trigger operation');
  const identities =
    pending.operation === 'publishTrigger'
      ? []
      : pending.operation === 'decideTriggerFire'
        ? [pending.triggerId, pending.fireId]
        : [pending.triggerId];
  if (
    identities.some((identity) => typeof identity !== 'string' || !identifier.test(identity)) ||
    Object.keys(pending).length !== identities.length + 3 ||
    !Number.isSafeInteger(pending.attempts) ||
    pending.attempts < 1
  )
    throw Error('Invalid pending trigger operation');
  checkPending(pending);
}
function checkPending(pending: Pending) {
  validate(target(pending).request!, pending.body);
}
function checkReceipt(p: Pending, receipt: unknown) {
  validate(target(p).response!, receipt);
  const value = receipt as Record<string, unknown>,
    body = p.body as Record<string, unknown>;
  if (p.operation === 'publishTrigger') {
    if (!equal((receipt as TriggerView).definition, body.definition))
      throw new Failure('protocol.identity', 'Published definition differs');
  } else if (p.operation === 'setTriggerState') {
    if ((receipt as TriggerView).definition.id !== p.triggerId || (receipt as TriggerView).state !== body.state)
      throw new Failure('protocol.identity', 'Trigger state response differs');
  } else if (
    value.triggerId !== p.triggerId ||
    (p.operation === 'deliverTriggerEvent'
      ? value.occurrenceKey !== `event:${body.idempotencyKey}` || value.revision !== body.revision
      : value.id !== p.fireId)
  )
    throw new Failure('protocol.identity', 'Occurrence response differs');
}
export interface Book {
  version: 1;
  active: string;
  drafts: Record<string, Form>;
  eventKey: string;
  payload: string;
  pending?: Pending;
}
interface Storage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}
export class TriggerState {
  book: Book;
  readonly key: string;
  private storage: Storage;
  constructor(storage: Storage, host: string) {
    this.storage = storage;
    this.key = `armillary.triggers.v2.${encodeURIComponent(host)}`;
    try {
      const raw = storage.getItem(this.key);
      const book = raw
        ? parse(raw)
        : { version: 1, active: 'new', drafts: { new: blank() }, eventKey: '', payload: '{}' };
      const b = book as Book;
      if (
        !b ||
        b.version !== 1 ||
        typeof b.active !== 'string' ||
        !b.drafts ||
        !Object.hasOwn(b.drafts, b.active) ||
        Object.keys(b.drafts).length > 64 ||
        typeof b.eventKey !== 'string' ||
        typeof b.payload !== 'string'
      )
        throw Error('Invalid trigger state');
      for (const f of Object.values(b.drafts))
        for (const [key, value] of Object.entries(blank()))
          if (typeof f[key as keyof Form] !== typeof value) throw Error('Invalid trigger draft');
      if (b.pending) checkStored(b.pending);
      this.book = b;
    } catch {
      throw new Failure('config.storage', 'Trigger drafts are unavailable or corrupt');
    }
  }
  save(next: Book) {
    try {
      const encoded = JSON.stringify(next);
      if (
        new TextEncoder().encode(encoded).length > ProtocolLimits.requestBytes ||
        Object.keys(next.drafts).length > 64
      )
        throw Error('Draft limit');
      this.storage.setItem(this.key, encoded);
    } catch {
      throw new Failure('config.storage', 'Could not persist trigger intent');
    }
    this.book = next;
  }
  edit(f: Form) {
    this.save({ ...this.book, drafts: { ...this.book.drafts, [this.book.active]: f } });
  }
  select(key: string, initial: Form) {
    this.save({ ...this.book, active: key, drafts: { ...this.book.drafts, [key]: this.book.drafts[key] ?? initial } });
  }
  async submit(request: (target: Route, body?: unknown) => Promise<unknown>, next?: Intent): Promise<unknown> {
    if (this.book.pending && next && !equal({ ...this.book.pending, attempts: 0 }, { ...next, attempts: 0 }))
      throw new Failure('trigger.uncertain', 'Retry saved trigger intent');
    const p = this.book.pending ?? (next ? { ...next, attempts: 0 } : undefined);
    if (!p) throw new Failure('submission.empty', 'No saved trigger request');
    const pending: Pending = { ...p, attempts: p.attempts + 1 };
    checkPending(pending);
    this.save({ ...this.book, pending });
    let receipt: unknown;
    try {
      receipt = await request(target(pending), pending.body);
      checkReceipt(pending, receipt);
    } catch (error) {
      receipt = undefined;
      // A publish retry is a CAS conflict after a lost successful response.
      if (pending.operation === 'publishTrigger') {
        const original = pending.body as { definition: TriggerDefinition; expectedVersion: number };
        try {
          const current = (await request(route('getTrigger', { triggerId: original.definition.id }))) as TriggerView;
          validate('TriggerView', current);
          if (equal(current.definition, original.definition) && current.version >= original.expectedVersion + 1)
            receipt = current;
        } catch {
          /* Preserve uncertainty when the current definition cannot be read. */
        }
      }
      if (receipt === undefined) {
        if (error instanceof Failure && error.rejected && pending.attempts === 1)
          this.save({ ...this.book, pending: undefined });
        throw error;
      }
    }
    this.save({ ...this.book, pending: undefined });
    return receipt;
  }
}
