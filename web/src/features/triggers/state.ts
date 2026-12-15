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
  workspace: string;
  schedule: 'Cron' | 'Event' | 'Mail';
  expression: string;
  timezone: string;
  fold: string;
  recurring: boolean;
  missed: string;
  grace: string;
  jitter: string;
  name: string;
  schema: string;
  mailbox: string;
  mailFrom: string;
  mailSubject: string;
  action: 'Prompt' | 'Workflow';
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
    workspace: '',
    schedule: 'Cron',
    expression: '0 * * * *',
    timezone: 'UTC',
    fold: 'First',
    recurring: true,
    missed: 'Review',
    grace: '60',
    jitter: '0',
    name: 'Ready',
    schema: '{}',
    mailbox: '',
    mailFrom: '',
    mailSubject: '',
    action: 'Prompt',
    input: '',
    workflow: '',
    workflowInput: '{}',
    eventPayload: false,
    overlap: 'Defer',
    expiration: '0',
  };
}
export function form(view: TriggerView): Form {
  const d = view.Definition,
    s = d.Schedule,
    a = d.Action;
  return {
    ...blank(),
    id: d.Id,
    revision: String(d.Revision + 1),
    expected: String(view.Version),
    recipe: d.Recipe.Id,
    workspace: d.WorkspaceId,
    schedule: s.Kind,
    ...(s.Kind === 'Cron'
      ? {
          expression: s.Expression,
          timezone: s.Timezone,
          fold: s.Fold,
          recurring: s.Recurring,
          missed: s.MissedPolicy,
          grace: String(s.GraceSeconds),
          jitter: String(s.JitterSeconds),
        }
      : s.Kind === 'Mail'
        ? { mailbox: s.Mailbox.Id, mailFrom: s.From ?? '', mailSubject: s.Subject ?? '' }
        : { name: s.Name, schema: JSON.stringify(s.PayloadSchema, null, 2) }),
    action: a.Kind,
    ...(a.Kind === 'Prompt'
      ? { input: a.Input }
      : { workflow: a.Workflow, workflowInput: JSON.stringify(a.Input, null, 2) }),
    eventPayload: a.EventPayload,
    overlap: d.Overlap,
    expiration: String(d.ExpiresAtUnixMs),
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
    throw new Failure('Trigger.Invalid', 'Expected a nonnegative safe integer');
  return Number(value);
}
export function definition(f: Form): TriggerDefinition {
  const value = {
    Id: f.id,
    Revision: number(f.revision),
    Recipe: { Id: f.recipe },
    WorkspaceId: f.workspace,
    Schedule:
      f.schedule === 'Cron'
        ? {
            Kind: 'Cron',
            Expression: f.expression,
            Timezone: f.timezone,
            Fold: f.fold,
            Gap: 'Skip',
            Recurring: f.recurring,
            MissedPolicy: f.missed,
            GraceSeconds: number(f.grace),
            JitterSeconds: number(f.jitter),
          }
        : f.schedule === 'Mail'
          ? {
              Kind: 'Mail',
              Mailbox: { Id: f.mailbox },
              ...(f.mailFrom.trim() && { From: f.mailFrom.trim() }),
              ...(f.mailSubject.trim() && { Subject: f.mailSubject.trim() }),
            }
          : { Kind: 'Event', Name: f.name, PayloadSchema: parse(f.schema) },
    Action:
      f.action === 'Prompt'
        ? { Kind: 'Prompt', Input: f.input, EventPayload: f.eventPayload }
        : { Kind: 'Workflow', Workflow: f.workflow, Input: parse(f.workflowInput), EventPayload: f.eventPayload },
    Overlap: f.overlap,
    ExpiresAtUnixMs: number(f.expiration),
  };
  validate('TriggerDefinition', value);
  return value as TriggerDefinition;
}
/** A trigger mutation: the operation that performs it, the identities in its path, and its request body. */
export type Intent =
  | { operation: 'PublishTrigger'; body: unknown }
  | { operation: 'SetTriggerState'; triggerId: string; body: unknown }
  | { operation: 'DeliverTriggerEvent'; triggerId: string; body: unknown }
  | { operation: 'DecideTriggerFire'; triggerId: string; fireId: string; body: unknown };
export type Pending = Intent & { attempts: number };
const identifier = /^[A-Za-z0-9_-]+$/;
/** The request target of an intent. It names the body type in `request` and the receipt type in `response`. */
function target(intent: Intent): Route {
  switch (intent.operation) {
    case 'PublishTrigger':
      return route(intent.operation);
    case 'SetTriggerState':
    case 'DeliverTriggerEvent':
      return route(intent.operation, { TriggerId: intent.triggerId });
    case 'DecideTriggerFire':
      return route(intent.operation, { TriggerId: intent.triggerId, FireId: intent.fireId });
  }
}
/** A pending intent read back from storage names a trigger operation, exactly the identities of its path, and a body of its request type. */
function checkStored(pending: Pending) {
  if (!['PublishTrigger', 'SetTriggerState', 'DeliverTriggerEvent', 'DecideTriggerFire'].includes(pending.operation))
    throw Error('Invalid pending trigger operation');
  const identities =
    pending.operation === 'PublishTrigger'
      ? []
      : pending.operation === 'DecideTriggerFire'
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
  if (p.operation === 'PublishTrigger') {
    if (!equal((receipt as TriggerView).Definition, body.Definition))
      throw new Failure('Protocol.Identity', 'Published definition differs');
  } else if (p.operation === 'SetTriggerState') {
    if ((receipt as TriggerView).Definition.Id !== p.triggerId || (receipt as TriggerView).State !== body.State)
      throw new Failure('Protocol.Identity', 'Trigger state response differs');
  } else if (
    value.TriggerId !== p.triggerId ||
    (p.operation === 'DeliverTriggerEvent'
      ? value.OccurrenceKey !== `event:${body.IdempotencyKey}` || value.Revision !== body.Revision
      : value.Id !== p.fireId)
  )
    throw new Failure('Protocol.Identity', 'Occurrence response differs');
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
    this.key = `Armillary.Triggers.${encodeURIComponent(host)}`;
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
      throw new Failure('Config.Storage', 'Trigger drafts are unavailable or corrupt');
    }
  }
  save(next: Book) {
    try {
      const encoded = JSON.stringify(next);
      if (
        new TextEncoder().encode(encoded).length > ProtocolLimits.RequestBytes ||
        Object.keys(next.drafts).length > 64
      )
        throw Error('Draft limit');
      this.storage.setItem(this.key, encoded);
    } catch {
      throw new Failure('Config.Storage', 'Could not persist trigger intent');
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
      throw new Failure('Trigger.Uncertain', 'Retry saved trigger intent');
    const p = this.book.pending ?? (next ? { ...next, attempts: 0 } : undefined);
    if (!p) throw new Failure('Submission.Empty', 'No saved trigger request');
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
      if (pending.operation === 'PublishTrigger') {
        const original = pending.body as { Definition: TriggerDefinition; ExpectedVersion: number };
        try {
          const current = (await request(route('GetTrigger', { TriggerId: original.Definition.Id }))) as TriggerView;
          validate('TriggerView', current);
          if (equal(current.Definition, original.Definition) && current.Version >= original.ExpectedVersion + 1)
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
