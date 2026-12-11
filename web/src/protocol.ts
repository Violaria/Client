import * as validators from './validators.js';
import { ProtocolLimits, ClassifyFault } from '@armillary/protocol';
import type {
  FaultClass,
  Event,
  Message,
  SessionView,
  RunView,
  ApprovalView,
  JobSummary,
  ContextInputComposition,
  ContextMeasurement,
  ContextCompaction,
  AutomaticCompactionState,
  TaskMemo,
  MemoryContext,
  SessionSnapshot,
  SessionSettings,
  SourceMemoryContext,
  ModelCallEvent,
  ArtifactRef,
  AttentionEvent,
} from '@armillary/protocol';
/** Whether a publication was refused because the state it expected has changed. */
export function conflicted(error: unknown): boolean {
  return error instanceof Failure && error.class === 'Conflict';
}
export class Failure extends Error {
  code: string;
  /** The Protocol fault class: the one the Host reported with the fault, or the registry's classification of `code` for a fault raised by this page. */
  class: FaultClass;
  rejected: boolean;
  readonly params: unknown;
  constructor(
    code: string,
    message: string,
    rejected = false,
    classification: FaultClass = ClassifyFault(code),
    params?: unknown,
  ) {
    super(message);
    this.code = code;
    this.class = classification;
    this.params = params;
    this.rejected = rejected;
  }
}
export function validate(name: string, value: unknown): void {
  const validator = validators[name as keyof typeof validators];
  if (!validator) throw new Failure('Protocol.Type', 'Unknown wire type');
  if (!validator(value)) throw new Failure('Protocol.Invalid', `Invalid ${name}`);
}
export interface Snapshot {
  SourceMemoryContext?: SourceMemoryContext;
  MemoryContext?: MemoryContext;
  Session: SessionView;
  Cursor: string;
  Messages: Message[];
  Runs: RunView[];
  Approvals: ApprovalView[];
  Jobs?: JobSummary[];
  ContextMeasurement?: ContextMeasurement;
  ContextInputComposition?: ContextInputComposition;
  Compaction?: ContextCompaction;
  AutomaticCompaction?: AutomaticCompactionState;
  TaskMemo?: TaskMemo;
  ConfigSnapshot: SessionSnapshot;
  Settings?: SessionSettings;
}
const cursorPattern = /^(0|[1-9][0-9]*)$/;
export function validateSnapshot(value: unknown, session?: string): Snapshot {
  const snapshot = value as Snapshot;
  if (
    !snapshot ||
    typeof snapshot.Cursor !== 'string' ||
    !cursorPattern.test(snapshot.Cursor) ||
    !Array.isArray(snapshot.Messages) ||
    !Array.isArray(snapshot.Runs) ||
    !Array.isArray(snapshot.Approvals)
  ) {
    throw new Failure('Protocol.Invalid', 'Invalid snapshot');
  }
  validate('SessionView', snapshot.Session);
  validate('SessionSnapshot', snapshot.ConfigSnapshot);
  if (snapshot.Settings !== undefined) validate('SessionSettings', snapshot.Settings);
  const owner = snapshot.Session.Id;
  if ((session && owner !== session) || snapshot.Session.Cursor !== snapshot.Cursor) {
    throw new Failure('Protocol.Identity', 'Snapshot identity disagrees');
  }
  for (const message of snapshot.Messages) {
    validate('Message', message);
  }
  for (const run of snapshot.Runs) {
    validate('RunView', run);
    if (run.SessionId !== owner) {
      throw new Failure('Protocol.Identity', 'Run belongs to another session');
    }
  }
  for (const approval of snapshot.Approvals) {
    validate('ApprovalView', approval);
  }
  if (snapshot.Jobs !== undefined) {
    if (!Array.isArray(snapshot.Jobs)) {
      throw new Failure('Protocol.Invalid', 'Invalid jobs');
    }
    for (const job of snapshot.Jobs) {
      validate('JobSummary', job);
      if (job.SessionId !== owner) {
        throw new Failure('Protocol.Identity', 'Job belongs to another session');
      }
    }
  }
  validateSnapshotContext(snapshot);
  return snapshot;
}
/** Checks the optional context records of a snapshot against its Session and Runs. */
function validateSnapshotContext(snapshot: Snapshot): void {
  const owner = snapshot.Session.Id;
  const ownsRun = (runId: string) => snapshot.Runs.some((run) => run.Id === runId);
  if (snapshot.ContextMeasurement !== undefined) {
    validate('ContextMeasurement', snapshot.ContextMeasurement);
  }
  if (snapshot.ContextInputComposition !== undefined) {
    validate('ContextInputComposition', snapshot.ContextInputComposition);
    if (snapshot.ContextInputComposition.RequestId !== snapshot.ContextMeasurement?.RequestId) {
      throw new Failure('Protocol.Identity', 'Context composition belongs to another measurement');
    }
  }
  if (snapshot.Compaction !== undefined) {
    validate('ContextCompaction', snapshot.Compaction);
    if (snapshot.Compaction.SessionId !== owner) {
      throw new Failure('Protocol.Identity', 'Compaction belongs to another session');
    }
  }
  if (snapshot.AutomaticCompaction !== undefined) {
    validate('AutomaticCompactionState', snapshot.AutomaticCompaction);
    if (snapshot.AutomaticCompaction.LastAttempt.SessionId !== owner) {
      throw new Failure('Protocol.Identity', 'Automatic attempt belongs to another session');
    }
  }
  if (snapshot.TaskMemo !== undefined) validate('TaskMemo', snapshot.TaskMemo);
  const memory = snapshot.MemoryContext;
  if (memory !== undefined) {
    validate('MemoryContext', memory);
    if (memory.SessionId !== owner || !ownsRun(memory.RunId)) {
      throw new Failure('Protocol.Identity', 'Memory context belongs to another Session or Run');
    }
  }
  const source = snapshot.SourceMemoryContext;
  if (source !== undefined) {
    validate('SourceMemoryContext', source);
    if (source.SessionId !== owner || !ownsRun(source.RunId) || source.Execution) {
      throw new Failure('Protocol.Identity', 'Source context belongs to another Session or Run');
    }
  }
}
const known = new Set([
  'Session.State',
  'Session.Settings',
  'Session.ApprovalMode',
  'Run.Accepted',
  'Run.State',
  'Message.Committed',
  'Tool.Intent',
  'Tool.Result',
  'Approval.Requested',
  'Approval.Decided',
  'Checkpoint.Saved',
  'Model.Text',
  'Model.Reasoning',
  'Model.Usage',
]);
export class Projection {
  cursor: bigint;
  session: string;
  constructor(session: string, cursor: string) {
    this.session = session;
    this.cursor = BigInt(cursor);
  }
  accept(event: Event): boolean {
    validate('Event', event);
    if (event.SessionId !== this.session) throw new Failure('Events.Session', 'Wrong session');
    const sequence = BigInt(event.Sequence);
    if (event.EventId !== `${this.session}:${sequence}`) throw new Failure('Events.Id', 'ID disagrees with sequence');
    if (sequence <= this.cursor) return false;
    if (sequence !== this.cursor + 1n) throw new Failure('Events.Gap', 'Event gap requires a new snapshot');
    if (!known.has(event.Type) && !event.Type.startsWith('Extension.'))
      throw new Failure('Protocol.CriticalEvent', 'Unknown critical event');
    this.cursor = sequence;
    return true;
  }
}
/** Splits an event stream into frames; a subclass admits the value each frame carries. */
abstract class FrameDecoder<Item> {
  private decoder = new TextDecoder('utf-8', { fatal: true });
  private pending = '';
  private data: string[] = [];
  private kind = '';
  private id = '';
  push(bytes: Uint8Array): Item[] {
    try {
      this.pending += this.decoder.decode(bytes, { stream: true });
    } catch {
      throw new Failure('Protocol.Utf8', 'Invalid UTF-8 event stream');
    }
    const events: Item[] = [];
    let end = this.pending.indexOf('\n');
    while (end !== -1) {
      const line = this.pending.slice(0, end).replace(/\r$/, '');
      this.pending = this.pending.slice(end + 1);
      if (!line) {
        const event = this.frame();
        if (event) {
          events.push(event);
        }
      } else if (line.startsWith('data:')) {
        this.data.push(line.slice(5).replace(/^ /, ''));
      } else if (line.startsWith('event:')) {
        this.kind = line.slice(6).trim();
      } else if (line.startsWith('id:')) {
        this.id = line.slice(3).trim();
      }
      if (this.data.reduce((total, part) => total + part.length, 0) > ProtocolLimits.EventFrameBytes) {
        throw new Failure('Protocol.Limit', 'Event frame is too large');
      }
      end = this.pending.indexOf('\n');
    }
    if (this.pending.length > ProtocolLimits.EventFrameBytes) {
      throw new Failure('Protocol.Limit', 'Event line is too large');
    }
    return events;
  }
  /** Ends the frame the decoder has collected: the item it carries, or nothing for a frame without data such as a keep-alive. */
  private frame(): Item | undefined {
    const kind = this.kind;
    const id = this.id;
    const data = this.data;
    this.kind = '';
    this.id = '';
    this.data = [];
    if (!data.length) {
      return undefined;
    }
    let value: unknown;
    try {
      value = JSON.parse(data.join('\n'));
    } catch {
      throw new Failure('Protocol.Json', 'Invalid event JSON');
    }
    if (kind === 'Protocol.Error') {
      if (typeof value !== 'object' || value === null || !('Code' in value) || typeof value.Code !== 'string') {
        throw new Failure('Protocol.Invalid', 'Invalid event stream fault');
      }
      throw new Failure(value.Code, 'Event stream requires resynchronization');
    }
    return this.admit(id, value);
  }
  protected abstract admit(id: string, value: unknown): Item;
}
/** Decodes a Session's event stream. */
export class SseDecoder extends FrameDecoder<Event> {
  protected admit(id: string, value: unknown): Event {
    validate('Event', value);
    const event = value as Event;
    if (event.EventId !== id) {
      throw new Failure('Events.Id', 'SSE ID disagrees with payload');
    }
    return event;
  }
}
/** Decodes the attention event stream. Each frame's ID is the attention sequence of its event. */
export class AttentionDecoder extends FrameDecoder<AttentionEvent> {
  protected admit(id: string, value: unknown): AttentionEvent {
    validate('AttentionEvent', value);
    const event = value as AttentionEvent;
    if (event.Sequence !== id) {
      throw new Failure('Events.Id', 'SSE ID disagrees with payload');
    }
    return event;
  }
}
/** Decodes the event stream of one model call. Status events carry the ID `call:sequence`; live output deltas carry none. */
export class CallDecoder extends FrameDecoder<ModelCallEvent> {
  private call: string;
  constructor(call: string) {
    super();
    this.call = call;
  }
  protected admit(id: string, value: unknown): ModelCallEvent {
    validate('ModelCallEvent', value);
    const event = value as ModelCallEvent;
    if (id !== (event.Kind === 'Output.Delta' ? '' : `${this.call}:${event.Sequence}`)) {
      throw new Failure('Events.Id', 'SSE ID disagrees with payload');
    }
    return event;
  }
}
/** Whether an artifact belongs to the Session. */
export function ownedBySession(ref: ArtifactRef, session: string): boolean {
  return ref.Owner.Kind === 'Session' && ref.Owner.Id === session;
}
/** Draft state is client-owned and keyed by Session. Applying events never touches it. */
export class Drafts {
  private values = new Map<string, string>();
  get(session: string): string {
    return this.values.get(session) ?? '';
  }
  set(session: string, value: string): void {
    this.values.set(session, value);
  }
  clear(session: string): void {
    this.values.delete(session);
  }
}
