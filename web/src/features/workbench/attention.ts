import { ProtocolLimits } from '@armillary/protocol';
import type { AttentionItem, AttentionList } from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import type { Api } from '../../api.ts';

/** Attention pages use the same byte budget as an event frame. */
export const ATTENTION_PAGE_BYTES = ProtocolLimits.EventFrameBytes;

export async function readAttention(read: (target: Route) => Promise<unknown>, signal: AbortSignal) {
  const items = new Map<string, AttentionItem>();
  let cursor: string | undefined;
  let after: string | undefined;
  let offset = 0;
  // Replay from the first page's cursor so concurrent changes arrive as events.
  do {
    signal.throwIfAborted();
    const value = await read(route('ListAttention', {}, after === undefined ? undefined : { After: after }));
    validate('AttentionList', value);
    const page = value as AttentionList;
    offset += ProtocolLimits.AttentionPage;
    if (
      page.Items.length > ProtocolLimits.AttentionPage ||
      (page.Next !== undefined && (page.Items.length !== ProtocolLimits.AttentionPage || page.Next !== String(offset)))
    ) {
      throw new Failure('Protocol.Invalid', 'Invalid attention page');
    }
    cursor ??= page.Cursor;
    for (const item of page.Items) items.set(item.Id, item);
    after = page.Next;
  } while (after !== undefined);
  return { items: [...items.values()], cursor };
}

export function markSessionSeen(api: Api, session: string, cursor: string) {
  return api.request(route('MarkSessionSeen', { SessionId: session }), { Cursor: cursor });
}

export function markOutcomesSeen(api: Api, items: readonly AttentionItem[], report: (error: unknown) => void) {
  const latest = new Map<string, bigint>();
  for (const { Kind: kind, Subject: subject, SessionSequence: sessionSequence } of items) {
    if ((kind !== 'Completed' && kind !== 'Failed') || !subject.SessionId || sessionSequence === undefined) continue;
    const sequence = BigInt(sessionSequence);
    const other = latest.get(subject.SessionId);
    if (other === undefined || sequence > other) latest.set(subject.SessionId, sequence);
  }
  for (const [session, sequence] of latest) markSessionSeen(api, session, String(sequence)).catch(report);
}
