/** The page's workbench state: the layout kept in this browser, the attention list and stream, and live Session panes. */
import type { RuleScope } from '../permissions/client.ts';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { AttentionEvent, AttentionItem } from '@armillary/protocol';
import { Api, supports } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validateSnapshot } from '../../protocol.ts';
import type { Snapshot } from '../../protocol.ts';
import { eventEffect, modelDelta } from '../../app/events.ts';
import { coalesced } from '../../app/coalesce.ts';
import { Workbench, decode, encode, priority } from './model.ts';
import type { View } from './model.ts';
import { Notices, decide } from './notification.ts';
import { ATTENTION_PAGE_BYTES, readAttention } from './attention.ts';

type Report = (error: unknown) => void;
const terminal = new Set(['completed', 'cancelled', 'failed', 'interrupted', 'reconcileRequired']);
/** The pause before the attention list is read again after its stream ended with a fault. */
const ATTENTION_RETRY_MS = 10000;

/** The layout of this browser for the Host and principal: read once, saved after every change. */
export function useWorkbench(api: Api, report: Report) {
  const key = `armillary.workbench/${api.hostId}/${api.identity?.principal.id ?? ''}`;
  const [state] = useState(() => {
    try {
      const stored = localStorage.getItem(key);
      return { workbench: stored === null ? Workbench.create() : decode(JSON.parse(stored)), fault: null };
    } catch (error) {
      const fault =
        error instanceof Failure ? error : new Failure('workbench.layout', 'Saved workbench is unusable: not JSON');
      return { workbench: Workbench.create(), fault };
    }
  });
  const [, setVersion] = useState(0);
  useEffect(() => {
    if (state.fault) report(state.fault);
  }, [state, report]);
  /** Applies `edit` to the workbench, saves it and draws it again. */
  const change = useCallback(
    (edit: (workbench: Workbench) => void) => {
      edit(state.workbench);
      try {
        localStorage.setItem(key, JSON.stringify(encode(state.workbench)));
      } catch {
        report(new Failure('submission.storage', 'Client preferences storage is unavailable'));
      }
      setVersion((version) => version + 1);
    },
    [key, state, report],
  );
  return { workbench: state.workbench, change };
}

/** Orders items as the sidebar lists them: what needs the person first, newest first within a priority. */
function ordered(items: AttentionItem[]): AttentionItem[] {
  return [...items].sort(
    (left, right) =>
      priority(right.kind) - priority(left.kind) || Number(BigInt(right.sequence) - BigInt(left.sequence)),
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
 * rule gives for its events. `viewing` is the Session the focused pane shows; its outcomes are marked seen.
 * `changed` receives the items after every change, for settled tabs to come back.
 */
export function useAttention(
  api: Api,
  enabled: boolean,
  viewing: string | null,
  changed: (items: AttentionItem[]) => void,
  report: Report,
) {
  const [items, setItems] = useState<AttentionItem[]>([]);
  const current = useRef<AttentionItem[]>([]);
  const viewingRef = useRef(viewing);
  viewingRef.current = viewing;
  const changedRef = useRef(changed);
  changedRef.current = changed;
  const [notices] = useState(() => new Notices());
  const [, setTick] = useState(0);
  const available = enabled && supports(api, 'attentionView') && api.holds('sessions:read');
  const markSeen = useCallback(
    (session: string, cursor: string) => {
      api.request(route('markSessionSeen', { sessionId: session }), { cursor }).catch(report);
    },
    [api, report],
  );
  const publish = useCallback((next: AttentionItem[]) => {
    current.current = ordered(next);
    setItems(current.current);
    changedRef.current(current.current);
  }, []);
  useEffect(() => {
    if (!available) return;
    const controller = new AbortController();
    const { signal } = controller;
    const onEvent = (event: AttentionEvent) => {
      const now = Date.now();
      const rest = current.current.filter((item) => item.id !== event.itemId);
      if (event.kind === 'attention.upserted' && event.item) publish([...rest, event.item]);
      else {
        publish(rest);
        notices.retire(event.itemId, now);
      }
      const decision = decide(event, viewingRef.current);
      if (decision.notify && event.item) notices.push(event.item, now);
      const session = event.item?.subject.sessionId;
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
          if (error instanceof Failure && error.code === 'events.resetRequired') continue;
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
      .filter((item) => item.subject.sessionId === viewing && (item.kind === 'completed' || item.kind === 'failed'))
      .flatMap((item) => (item.sessionSequence === undefined ? [] : [BigInt(item.sessionSequence)]));
    if (seen.length > 0) markSeen(viewing, String(seen.reduce((left, right) => (left > right ? left : right))));
  }, [viewing, items, markSeen]);
  /** Marks the outcomes of every Session seen. */
  const seeAll = useCallback(() => {
    const latest = new Map<string, bigint>();
    for (const { kind, subject, sessionSequence } of current.current) {
      if ((kind !== 'completed' && kind !== 'failed') || !subject.sessionId || sessionSequence === undefined) continue;
      const sequence = BigInt(sessionSequence);
      const other = latest.get(subject.sessionId);
      if (other === undefined || sequence > other) latest.set(subject.sessionId, sequence);
    }
    for (const [session, sequence] of latest) markSeen(session, String(sequence));
  }, [markSeen]);
  const dismiss = useCallback(() => {
    notices.dismiss(Date.now());
    setTick((tick) => tick + 1);
  }, [notices]);
  return { available, items, notice: notices.visible(), waiting: notices.waiting(), dismiss, seeAll };
}

/** Streamed text of a Run until its message commits. */
export type Partial = Record<string, { text: string; reasoning: string }>;
/** A Session a pane shows: its snapshot, kept current by its event stream, and the text still streaming. */
export function useSessionFeed(api: Api, session: string | undefined, report: Report) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [partial, setPartial] = useState<Partial>({});
  const [jobRevision, setJobRevision] = useState(0);
  useEffect(() => {
    setSnapshot(null);
    setPartial({});
    if (session === undefined) return;
    const controller = new AbortController();
    let cursor: string | undefined;
    const load = async () => {
      const next = validateSnapshot(await api.request(route('sessionSnapshot', { sessionId: session })), session);
      if (controller.signal.aborted || (cursor !== undefined && BigInt(cursor) > BigInt(next.cursor))) return next;
      cursor = next.cursor;
      setSnapshot(next);
      setPartial((old) =>
        Object.fromEntries(
          Object.entries(old).filter(([id]) => !next.runs.some((run) => run.id === id && terminal.has(run.state))),
        ),
      );
      return next;
    };
    load()
      .then((initial) => {
        if (controller.signal.aborted) return;
        const reload = coalesced(load, report);
        return api.observe(
          session,
          initial.cursor,
          controller.signal,
          (event) => {
            const effect = eventEffect(event, cursor);
            if (effect === 'delta') {
              const delta = modelDelta(event);
              setPartial((previous) => {
                const old = previous[delta.run] ?? { text: '', reasoning: '' };
                return { ...previous, [delta.run]: { ...old, [delta.field]: old[delta.field] + delta.text } };
              });
            } else if (effect === 'jobs') setJobRevision((revision) => revision + 1);
            else if (effect !== 'none') reload();
          },
          (next) => {
            cursor = next.cursor;
            setSnapshot(next);
            setPartial({});
          },
        );
      })
      .catch((error) => {
        if (!controller.signal.aborted) report(error);
      });
    return () => controller.abort();
  }, [api, session, report]);
  /** Decides an approval of the Session; its events then bring the decision in. */
  const decide = useCallback(
    (approval: string, decision: string, previewDigest?: string, remember?: RuleScope) =>
      api
        .request(route('decideApproval', { approvalId: approval }), {
          decision,
          ...(previewDigest ? { previewDigest } : {}),
          ...(remember ? { remember } : {}),
        })
        .then(() => undefined)
        .catch(report),
    [api, report],
  );
  return { snapshot, partial, jobRevision, decide };
}

/** The data a dragged Session or attention item carries onto a pane. */
export const VIEW_TYPE = 'application/x-armillary-view';
export function dragView(event: { dataTransfer: DataTransfer }, view: View): void {
  event.dataTransfer.setData(VIEW_TYPE, JSON.stringify(view));
  event.dataTransfer.effectAllowed = 'copy';
}
