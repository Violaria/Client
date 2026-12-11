import { ProtocolLimits } from '@armillary/protocol';
import type {
  PtyView,
  PtyIdentity,
  JobObservation,
  JobInteractionRequest,
  TerminalInteraction,
} from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { equal } from '../configuration/editor.ts';
import { Filter } from './filter.ts';

export const identity = () => new Failure('Protocol.Identity', 'Terminal execution identity or cursor differs');
export function bytes(data: string, limit: number): Uint8Array {
  if (data.length > 4 * Math.ceil(limit / 3)) throw identity();
  let decoded: string;
  try {
    decoded = atob(data);
  } catch {
    throw identity();
  }
  if (decoded.length > limit || btoa(decoded) !== data) throw identity();
  return Uint8Array.from(decoded, (character) => character.charCodeAt(0));
}
export function view(raw: unknown): { view: PtyView; bytes: Uint8Array } {
  validate('PtyView', raw);
  const view = raw as PtyView;
  const data = bytes(view.Data, ProtocolLimits.PtyOutputBytes);
  if (
    BigInt(view.NextCursor) - BigInt(view.FirstCursor) !== BigInt(data.length) ||
    [view.NextCursor, view.FirstCursor, view.AppliedSequence].some((n) => BigInt(n) > 18446744073709551615n)
  )
    throw identity();
  return { view, bytes: data };
}
export function inputBytes(data: Uint8Array): TerminalInteraction {
  if (!data.length || data.length > ProtocolLimits.PtyInputBytes)
    throw new Failure('Argument.Invalid', 'Terminal input exceeds its byte limit');
  return { Kind: 'Input', Data: btoa(String.fromCharCode(...data)) };
}
export function input(text: string, newline = false): TerminalInteraction {
  if (/[\x00-\x08\x0b-\x1f\x7f-\x9f]/u.test(text))
    throw new Failure('Argument.Invalid', 'Use named keys for terminal controls');
  return inputBytes(new TextEncoder().encode(text + (newline ? '\n' : '')));
}
export function request(view: PtyView, operation: TerminalInteraction): JobInteractionRequest {
  if (view.State !== 'Running' || view.CancelRequested)
    throw new Failure('Job.InteractionConflict', 'Terminal no longer accepts input');
  validate('TerminalInteraction', operation);
  const sequence = BigInt(view.AppliedSequence) + 1n;
  if (sequence > BigInt(ProtocolLimits.JobInteractions))
    throw new Failure('Job.InteractionConflict', 'Terminal input limit reached');
  return { Sequence: String(sequence), Operation: operation };
}
export function sameIdentity(left: PtyIdentity, right: PtyIdentity) {
  if (!equal(left, right)) throw identity();
}
export class Screen {
  view: PtyView | null = null;
  incomplete = false;
  private consumed = 0;
  private filter = new Filter();
  get cursor() {
    return this.view?.NextCursor ?? '0';
  }
  accept(raw: unknown, session: string, job: string): { reset: boolean; text: string; view: PtyView } {
    validate('JobObservation', raw);
    if (new TextEncoder().encode(JSON.stringify(raw)).length > ProtocolLimits.JobObservationBytes) throw identity();
    const next = view((raw as JobObservation).Value);
    if (next.view.Identity.SessionId !== session || next.view.Identity.JobId !== job) throw identity();
    if (this.view) {
      sameIdentity(this.view.Identity, next.view.Identity);
      if (BigInt(next.view.AppliedSequence) < BigInt(this.view.AppliedSequence)) throw identity();
    }
    const first = BigInt(next.view.FirstCursor),
      cursor = BigInt(this.cursor);
    if (first < cursor || (first !== cursor) !== next.view.Gap) throw identity();
    const incomplete = next.view.Gap || this.consumed + next.bytes.length > ProtocolLimits.TerminalRenderBytes;
    const reset = !this.view || incomplete;
    if (reset) {
      this.filter = new Filter();
      this.consumed = 0;
    }
    this.incomplete ||= incomplete;
    this.consumed += next.bytes.length;
    this.view = next.view;
    return { reset, text: this.filter.push(next.bytes, next.view.State !== 'Running'), view: next.view };
  }
}
