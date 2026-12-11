/** The tabs of the Session page, kept in this browser, and the attention list with its stream. */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { AttentionEvent, AttentionItem } from '@armillary/protocol';
import { Api, supports } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure } from '../../protocol.ts';
import { priority } from './priority.ts';
import { after, remaining, restored, shown } from './tabs.ts';
import { Notices, decide } from './notification.ts';
import { ATTENTION_PAGE_BYTES, readAttention } from './attention.ts';

type Report = (error: unknown) => void;
/** The pause before the attention list is read again after its stream ended with a fault. */
const ATTENTION_RETRY_MS = 10000;

export interface Tabs {
  list: readonly string[];
  /** Shows a Session, or HOME, in a tab of its own. */
  add: (session: string) => void;
  close: (session: string) => void;
}
/** The tabs of the Session page in this browser, following the Session on show. */
export function useTabs(
  api: Api,
  selected: string,
  select: (session: string) => void,
  known: ReadonlySet<string> | null,
  report: Report,
): Tabs {
  const key = `Armillary.Tabs/${api.hostId}/${api.identity?.Principal.Id ?? ''}`;
  const [list, setList] = useState(() => {
    try {
      return restored(JSON.parse(localStorage.getItem(key) ?? 'null'), selected);
    } catch {
      return restored(null, selected);
    }
  });
  const last = useRef(selected);
  useLayoutEffect(() => {
    const from = last.current;
    if (from === selected) return;
    last.current = selected;
    setList((tabs) => shown(tabs, from, selected));
  }, [selected]);
  useEffect(() => {
    if (!known) return;
    setList((tabs) => {
      const kept = remaining(tabs, known, selected);
      if (kept.length === tabs.length) return tabs;
      return kept.length ? kept : [selected];
    });
  }, [known, selected]);
  useEffect(() => {
    try {
      localStorage.setItem(key, JSON.stringify(list));
    } catch {
      report(new Failure('Submission.Storage', 'Client preferences storage is unavailable'));
    }
  }, [key, list, report]);
  return {
    list,
    add(session) {
      setList((tabs) => (tabs.includes(session) ? tabs : [...tabs, session]));
      select(session);
    },
    close(session) {
      if (session === selected) {
        const next = after(list, session);
        last.current = next;
        select(next);
      }
      setList((tabs) => tabs.filter((tab) => tab !== session));
    },
  };
}

/** Orders items as the lists show them: what needs the person first, newest first within a priority. */
function ordered(items: AttentionItem[]): AttentionItem[] {
  return [...items].sort(
    (left, right) =>
      priority(right.Kind) - priority(left.Kind) || Number(BigInt(right.Sequence) - BigInt(left.Sequence)),
  );
}
async function pause(milliseconds: number, signal: AbortSignal): Promise<void> {
  await new Promise<void>((resolve) => {
    const timer = setTimeout(resolve, milliseconds);
    signal.addEventListener('abort', () => (clearTimeout(timer), resolve()), { once: true });
  });
}

/**
 * The attention items the caller's grants reach, kept current by the attention stream, and the notices the Protocol
 * rule gives for its events. `viewing` is the Session on show; its outcomes are marked seen.
 */
export function useAttention(api: Api, enabled: boolean, viewing: string | null, report: Report) {
  const [items, setItems] = useState<AttentionItem[]>([]);
  const current = useRef<AttentionItem[]>([]);
  const viewingRef = useRef(viewing);
  viewingRef.current = viewing;
  const [notices] = useState(() => new Notices());
  const [, setTick] = useState(0);
  const available = enabled && supports(api, 'AttentionView') && api.holds('Sessions:Read');
  const markSeen = useCallback(
    (session: string, cursor: string) => {
      api.request(route('MarkSessionSeen', { SessionId: session }), { Cursor: cursor }).catch(report);
    },
    [api, report],
  );
  const publish = useCallback((next: AttentionItem[]) => {
    current.current = ordered(next);
    setItems(current.current);
  }, []);
  useEffect(() => {
    if (!available) return;
    const controller = new AbortController();
    const { signal } = controller;
    const onEvent = (event: AttentionEvent) => {
      const now = Date.now();
      const rest = current.current.filter((item) => item.Id !== event.ItemId);
      if (event.Kind === 'Attention.Upserted' && event.Item) publish([...rest, event.Item]);
      else {
        publish(rest);
        notices.retire(event.ItemId, now);
      }
      const decision = decide(event, viewingRef.current);
      if (decision.notify && event.Item) notices.push(event.Item, now);
      const session = event.Item?.Subject.SessionId;
      if (decision.markSeen !== null && session !== undefined) markSeen(session, decision.markSeen);
      setTick((tick) => tick + 1);
    };
    void (async () => {
      while (!signal.aborted) {
        try {
          const { items: listed, cursor } = await readAttention(
            (target) => api.request(target, undefined, {}, { bytes: ATTENTION_PAGE_BYTES, signal }),
            signal,
          );
          if (signal.aborted) return;
          publish(listed);
          await api.observeAttention(cursor, signal, onEvent);
        } catch (error) {
          if (signal.aborted) return;
          // A cursor older than the retained events reads the list again at once.
          if (error instanceof Failure && error.code === 'Events.ResetRequired') continue;
          report(error);
          await pause(ATTENTION_RETRY_MS, signal);
        }
      }
    })();
    const timer = setInterval(() => {
      const before = notices.visible();
      notices.tick(Date.now());
      if (notices.visible() !== before) setTick((tick) => tick + 1);
    }, 500);
    return () => {
      controller.abort();
      clearInterval(timer);
    };
  }, [api, available, notices, markSeen, publish, report]);
  // The person sees the outcomes of the Session they view.
  useEffect(() => {
    if (viewing === null) return;
    const seen = current.current
      .filter((item) => item.Subject.SessionId === viewing && (item.Kind === 'Completed' || item.Kind === 'Failed'))
      .flatMap((item) => (item.SessionSequence === undefined ? [] : [BigInt(item.SessionSequence)]));
    if (seen.length > 0) markSeen(viewing, String(seen.reduce((left, right) => (left > right ? left : right))));
  }, [viewing, items, markSeen]);
  /** Marks the outcomes of every Session seen. */
  const seeAll = useCallback(() => {
    const latest = new Map<string, bigint>();
    for (const { Kind: kind, Subject: subject, SessionSequence: sessionSequence } of current.current) {
      if ((kind !== 'Completed' && kind !== 'Failed') || !subject.SessionId || sessionSequence === undefined) continue;
      const sequence = BigInt(sessionSequence);
      const other = latest.get(subject.SessionId);
      if (other === undefined || sequence > other) latest.set(subject.SessionId, sequence);
    }
    for (const [session, sequence] of latest) markSeen(session, String(sequence));
  }, [markSeen]);
  const dismiss = useCallback(() => {
    notices.dismiss(Date.now());
    setTick((tick) => tick + 1);
  }, [notices]);
  return { available, items, notice: notices.visible(), waiting: notices.waiting(), dismiss, seeAll };
}
