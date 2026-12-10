import { ProtocolLimits } from '@armillary/protocol';
import type { AttentionItem, AttentionList } from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';

/** Attention pages use the same byte budget as an event frame. */
export const ATTENTION_PAGE_BYTES = ProtocolLimits.eventFrameBytes;

export async function readAttention(read: (target: Route) => Promise<unknown>, signal: AbortSignal) {
  const items = new Map<string, AttentionItem>();
  let cursor: string | undefined;
  let after: string | undefined;
  let offset = 0;
  // Replay from the first page's cursor so concurrent changes arrive as events.
  do {
    signal.throwIfAborted();
    const value = await read(route('listAttention', {}, after === undefined ? undefined : { after }));
    validate('AttentionList', value);
    const page = value as AttentionList;
    offset += ProtocolLimits.attentionPage;
    if (
      page.items.length > ProtocolLimits.attentionPage ||
      (page.next !== undefined && (page.items.length !== ProtocolLimits.attentionPage || page.next !== String(offset)))
    ) {
      throw new Failure('protocol.invalid', 'Invalid attention page');
    }
    cursor ??= page.cursor;
    for (const item of page.items) items.set(item.id, item);
    after = page.next;
  } while (after !== undefined);
  return { items: [...items.values()], cursor };
}
