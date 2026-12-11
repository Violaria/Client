import type { Event, FaultClass } from '@armillary/protocol';
import { Failure } from '../protocol.ts';
/** The browser session no longer exists on the server (it expired, or the server restarted): the page returns to the login form. Drafts and pending submissions stay in client storage under the same host and tab, so signing in again restores them. */
/** Codes that end the browser session: it is gone, or its key or principal no longer authenticates. */
const lostCodes: ReadonlySet<string> = new Set([
  'Auth.Required',
  'Auth.KeyInvalid',
  'Auth.KeyExpired',
  'Auth.KeyRevoked',
  'Auth.PrincipalDisabled',
]);
export function sessionLost(error: unknown): boolean {
  return error instanceof Failure && lostCodes.has(error.code);
}
// Fault classes that refuse a browser session.
const refusalClasses: ReadonlySet<FaultClass> = new Set<FaultClass>(['Unauthorized', 'Forbidden']);
/** Opening the page without a browser session was refused: the login form is the answer, and no error is shown. */
export function loginRefused(error: unknown): boolean {
  return error instanceof Failure && refusalClasses.has(error.class);
}
/** What an observed event asks of the page. */
export type Effect = 'delta' | 'jobs' | 'state' | 'snapshot' | 'none';
const snapshotExtensions = ['Extension.Model.', 'Extension.Input.', 'Extension.Compaction.'];
const snapshotEvents = new Set([
  'Extension.SourceMemory.Loaded',
  'Extension.Memory.Loaded',
  'Extension.Context.Measured',
]);
/**
 * A snapshot holds committed state up to its cursor. Streamed text, job lists and session lists are not part of it,
 * so only an event whose whole effect is "reload the snapshot" may be skipped when the snapshot is already past it.
 * The stream delivers every event once and in order; a snapshot loaded mid-stream is routinely ahead of it.
 */
export function eventEffect(event: Pick<Event, 'Type' | 'Sequence'>, snapshotCursor: string | undefined): Effect {
  const type = event.Type;
  if (type === 'Model.Text' || type === 'Model.Reasoning') return 'delta';
  if (type === 'Extension.Job.State' || type === 'Extension.Job.Output') return 'jobs';
  if (type === 'Session.State' || type === 'Run.State') return 'state';
  const reload =
    !type.startsWith('Extension.') ||
    snapshotEvents.has(type) ||
    snapshotExtensions.some((prefix) => type.startsWith(prefix));
  if (!reload) return 'none';
  return snapshotCursor !== undefined && BigInt(event.Sequence) <= BigInt(snapshotCursor) ? 'none' : 'snapshot';
}
/** One streamed fragment of model output: the Run it extends, the stream it belongs to and its text. */
export interface ModelDelta {
  run: string;
  field: 'text' | 'reasoning';
  text: string;
}
/** The key of streamed text that belongs to no Run: the Protocol leaves `Event.runId` optional. */
const NO_RUN = '';
/** Decodes a `model.text` or `model.reasoning` event. The Protocol requires its text; a delta without it is invalid. */
export function modelDelta(event: Pick<Event, 'Type' | 'RunId' | 'Payload'>): ModelDelta {
  const payload = event.Payload;
  if (typeof payload !== 'object' || payload === null || !('Text' in payload) || typeof payload.Text !== 'string') {
    throw new Failure('Protocol.Invalid', 'Invalid model delta');
  }
  return { run: event.RunId ?? NO_RUN, field: event.Type === 'Model.Text' ? 'text' : 'reasoning', text: payload.Text };
}
