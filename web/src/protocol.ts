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
  return error instanceof Failure && error.class === 'conflict';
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
  if (!validator) throw new Failure('protocol.type', 'Unknown wire type');
  if (!validator(value)) throw new Failure('protocol.invalid', `Invalid ${name}`);
}
export interface Snapshot {
  sourceMemoryContext?: SourceMemoryContext;
  memoryContext?: MemoryContext;
  session: SessionView;
  cursor: string;
  messages: Message[];
  runs: RunView[];
  approvals: ApprovalView[];
  jobs?: JobSummary[];
  contextMeasurement?: ContextMeasurement;
  contextInputComposition?: ContextInputComposition;
  compaction?: ContextCompaction;
  automaticCompaction?: AutomaticCompactionState;
  taskMemo?: TaskMemo;
  configSnapshot: SessionSnapshot;
  settings?: SessionSettings;
}
const cursorPattern = /^(0|[1-9][0-9]*)$/;
export function validateSnapshot(value: unknown, session?: string): Snapshot {
  const snapshot = value as Snapshot;
  if (
    !snapshot ||
    typeof snapshot.cursor !== 'string' ||
    !cursorPattern.test(snapshot.cursor) ||
    !Array.isArray(snapshot.messages) ||
    !Array.isArray(snapshot.runs) ||
    !Array.isArray(snapshot.approvals)
  ) {
    throw new Failure('protocol.invalid', 'Invalid snapshot');
  }
  validate('SessionView', snapshot.session);
  validate('SessionSnapshot', snapshot.configSnapshot);
  if (snapshot.settings !== undefined) validate('SessionSettings', snapshot.settings);
  const owner = snapshot.session.id;
  if ((session && owner !== session) || snapshot.session.cursor !== snapshot.cursor) {
    throw new Failure('protocol.identity', 'Snapshot identity disagrees');
  }
  for (const message of snapshot.messages) {
    validate('Message', message);
  }
  for (const run of snapshot.runs) {
    validate('RunView', run);
    if (run.sessionId !== owner) {
      throw new Failure('protocol.identity', 'Run belongs to another session');
    }
  }
  for (const approval of snapshot.approvals) {
    validate('ApprovalView', approval);
  }
  if (snapshot.jobs !== undefined) {
    if (!Array.isArray(snapshot.jobs)) {
      throw new Failure('protocol.invalid', 'Invalid jobs');
    }
    for (const job of snapshot.jobs) {
      validate('JobSummary', job);
      if (job.sessionId !== owner) {
        throw new Failure('protocol.identity', 'Job belongs to another session');
      }
    }
  }
  validateSnapshotContext(snapshot);
  return snapshot;
}
/** Checks the optional context records of a snapshot against its Session and Runs. */
function validateSnapshotContext(snapshot: Snapshot): void {
  const owner = snapshot.session.id;
  const ownsRun = (runId: string) => snapshot.runs.some((run) => run.id === runId);
  if (snapshot.contextMeasurement !== undefined) {
    validate('ContextMeasurement', snapshot.contextMeasurement);
  }
  if (snapshot.contextInputComposition !== undefined) {
    validate('ContextInputComposition', snapshot.contextInputComposition);
    if (snapshot.contextInputComposition.requestId !== snapshot.contextMeasurement?.requestId) {
      throw new Failure('protocol.identity', 'Context composition belongs to another measurement');
    }
  }
  if (snapshot.compaction !== undefined) {
    validate('ContextCompaction', snapshot.compaction);
    if (snapshot.compaction.sessionId !== owner) {
      throw new Failure('protocol.identity', 'Compaction belongs to another session');
    }
  }
  if (snapshot.automaticCompaction !== undefined) {
    validate('AutomaticCompactionState', snapshot.automaticCompaction);
    if (snapshot.automaticCompaction.lastAttempt.sessionId !== owner) {
      throw new Failure('protocol.identity', 'Automatic attempt belongs to another session');
    }
  }
  if (snapshot.taskMemo !== undefined) validate('TaskMemo', snapshot.taskMemo);
  const memory = snapshot.memoryContext;
  if (memory !== undefined) {
    validate('MemoryContext', memory);
    if (memory.sessionId !== owner || !ownsRun(memory.runId)) {
      throw new Failure('protocol.identity', 'Memory context belongs to another Session or Run');
    }
  }
  const source = snapshot.sourceMemoryContext;
  if (source !== undefined) {
    validate('SourceMemoryContext', source);
    if (source.sessionId !== owner || !ownsRun(source.runId) || source.execution) {
      throw new Failure('protocol.identity', 'Source context belongs to another Session or Run');
    }
  }
}
const known = new Set([
  'session.state',
  'session.settings',
  'session.approvalMode',
  'run.accepted',
  'run.state',
  'message.committed',
  'tool.intent',
  'tool.result',
  'approval.requested',
  'approval.decided',
  'checkpoint.saved',
  'model.text',
  'model.reasoning',
  'model.usage',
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
    if (event.sessionId !== this.session) throw new Failure('events.session', 'Wrong session');
    const sequence = BigInt(event.sequence);
    if (event.eventId !== `${this.session}:${sequence}`) throw new Failure('events.id', 'ID disagrees with sequence');
    if (sequence <= this.cursor) return false;
    if (sequence !== this.cursor + 1n) throw new Failure('events.gap', 'Event gap requires a new snapshot');
    if (!known.has(event.type) && !event.type.startsWith('extension.'))
      throw new Failure('protocol.criticalEvent', 'Unknown critical event');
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
      throw new Failure('protocol.utf8', 'Invalid UTF-8 event stream');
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
      if (this.data.reduce((total, part) => total + part.length, 0) > ProtocolLimits.eventFrameBytes) {
        throw new Failure('protocol.limit', 'Event frame is too large');
      }
      end = this.pending.indexOf('\n');
    }
    if (this.pending.length > ProtocolLimits.eventFrameBytes) {
      throw new Failure('protocol.limit', 'Event line is too large');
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
      throw new Failure('protocol.json', 'Invalid event JSON');
    }
    if (kind === 'protocol.error') {
      if (typeof value !== 'object' || value === null || !('code' in value) || typeof value.code !== 'string') {
        throw new Failure('protocol.invalid', 'Invalid event stream fault');
      }
      throw new Failure(value.code, 'Event stream requires resynchronization');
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
    if (event.eventId !== id) {
      throw new Failure('events.id', 'SSE ID disagrees with payload');
    }
    return event;
  }
}
/** Decodes the attention event stream. Each frame's ID is the attention sequence of its event. */
export class AttentionDecoder extends FrameDecoder<AttentionEvent> {
  protected admit(id: string, value: unknown): AttentionEvent {
    validate('AttentionEvent', value);
    const event = value as AttentionEvent;
    if (event.sequence !== id) {
      throw new Failure('events.id', 'SSE ID disagrees with payload');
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
    if (id !== (event.kind === 'output.delta' ? '' : `${this.call}:${event.sequence}`)) {
      throw new Failure('events.id', 'SSE ID disagrees with payload');
    }
    return event;
  }
}
/** Whether an artifact belongs to the Session. */
export function ownedBySession(ref: ArtifactRef, session: string): boolean {
  return ref.owner.kind === 'session' && ref.owner.id === session;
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
