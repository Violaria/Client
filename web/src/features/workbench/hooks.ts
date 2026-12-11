/** The page's workbench state: the layout kept in this browser, the attention list and stream, and live Session panes. */
import type { RuleScope } from '../permissions/client.ts';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { AttentionEvent, AttentionItem } from '@armillary/protocol';
import { Api, supports } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validateSnapshot } from '../../protocol.ts';
import type { Snapshot } from '../../protocol.ts';
import { eventEffect, modelDelta } from '../../app/events.ts';
import { coalesced } from '../../app/coalesce.ts';
import { committed, extended, held, streamedText, type Streams } from '../conversation/streaming.ts';
import { Workbench, decode, encode, priority } from './model.ts';
import type { View } from './model.ts';
import { Notices, decide } from './notification.ts';
import { ATTENTION_PAGE_BYTES, readAttention } from './attention.ts';

type Report = (error: unknown) => void;
const terminal = new Set(['Completed', 'Cancelled', 'Failed', 'Interrupted', 'ReconcileRequired']);
/** The pause before the attention list is read again after its stream ended with a fault. */
const ATTENTION_RETRY_MS = 10000;

/** The layout of this browser for the Host and principal: read once, saved after every change. */
export function useWorkbench(api: Api, report: Report) {
  const key = `Armillary.Workbench/${api.hostId}/${api.identity?.Principal.Id ?? ''}`;
  const [state] = useState(() => {
    try {
      const stored = localStorage.getItem(key);
      return { workbench: stored === null ? Workbench.create() : decode(JSON.parse(stored)), fault: null };
    } catch (error) {
      const fault =
        error instanceof Failure ? error : new Failure('Workbench.Layout', 'Saved workbench is unusable: not JSON');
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
        report(new Failure('Submission.Storage', 'Client preferences storage is unavailable'));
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
    changedRef.current(current.current);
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

/** A Session a pane shows: its snapshot, kept current by its event stream, and the text still streaming. */
export function useSessionFeed(api: Api, session: string | undefined, report: Report) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [streams, setStreams] = useState<Streams>({});
  const partial = useMemo(() => streamedText(streams), [streams]);
  const [jobRevision, setJobRevision] = useState(0);
  useEffect(() => {
    setSnapshot(null);
    setStreams({});
    if (session === undefined) return;
    const controller = new AbortController();
    let cursor: string | undefined;
    const load = async () => {
      const next = validateSnapshot(await api.request(route('SessionSnapshot', { SessionId: session })), session);
      if (controller.signal.aborted || (cursor !== undefined && BigInt(cursor) > BigInt(next.Cursor))) return next;
      cursor = next.Cursor;
      setSnapshot(next);
      setStreams((old) =>
        held(old, next.Cursor, (id) => next.Runs.some((run) => run.Id === id && terminal.has(run.State))),
      );
      return next;
    };
    load()
      .then((initial) => {
        if (controller.signal.aborted) return;
        const reload = coalesced(load, report);
        return api.observe(
          session,
          initial.Cursor,
          controller.signal,
          (event) => {
            if (event.Type === 'Message.Committed' && event.RunId)
              setStreams((previous) => committed(previous, event.RunId!, event.Sequence, cursor));
            const effect = eventEffect(event, cursor);
            if (effect === 'delta') {
              const delta = modelDelta(event);
              setStreams((previous) => extended(previous, delta));
            } else if (effect === 'jobs') setJobRevision((revision) => revision + 1);
            else if (effect !== 'none') reload();
          },
          (next) => {
            cursor = next.Cursor;
            setSnapshot(next);
            setStreams({});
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
        .request(route('DecideApproval', { ApprovalId: approval }), {
          Decision: decision,
          ...(previewDigest ? { PreviewDigest: previewDigest } : {}),
          ...(remember ? { Remember: remember } : {}),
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
