import { useEffect, useRef, useState } from 'react';
import { ProtocolHeaders } from '@armillary/protocol';
import type { SessionCronList, SessionCronFirePage, SessionCronView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { ClientState, browserExclusive, browserTabId } from '../../app/state.ts';
import type { CronPending } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';
import { CronSubmissions, blank, stored, request, receipt } from './state.ts';
import type { Form } from './state.ts';
export function useCrons(api: Api, session: string, revision: string, report: (e: unknown) => void) {
  const store = useRef<ClientState | null>(null),
    gate = useRef(false),
    epoch = useRef(0);
  const [ready, setReady] = useState(false),
    [busy, setBusy] = useState(false),
    [draft, setDraft] = useState(blank),
    [pending, setPending] = useState<CronPending | null>(null),
    [list, setList] = useState<SessionCronList>({ items: [], recent: [] }),
    [current, setCurrent] = useState<SessionCronView | null>(null),
    [history, setHistory] = useState<SessionCronFirePage>({ items: [] });
  async function refresh() {
    const serial = ++epoch.current;
    const value = await api.request(route('listSessionCrons', { sessionId: session }));
    validate('SessionCronList', value);
    const v = value as SessionCronList;
    if ([...v.items, ...v.recent].some((t) => t.sessionId !== session))
      throw new Failure('protocol.identity', 'Schedule list belongs to another Session');
    if (serial === epoch.current) {
      setList(v);
      setCurrent((old) => (old ? ([...v.items, ...v.recent].find((t) => t.id === old.id) ?? old) : null));
    }
  }
  async function guard(fn: () => Promise<void>) {
    if (gate.current) return;
    gate.current = true;
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      report(e);
    } finally {
      try {
        // The store exists once the tab identity resolves, and its pending intent is read then; before that none is shown.
        setPending(store.current?.cronPending(session) ?? null);
      } catch (e) {
        report(e);
      }
      gate.current = false;
      setBusy(false);
    }
  }
  useEffect(() => {
    let alive = true;
    void browserTabId()
      .then((tab) => {
        if (!alive) return;
        const s = new ClientState(localStorage, api.hostId, tab);
        store.current = s;
        setDraft(stored(s.cronDraft(session)));
        setPending(s.cronPending(session));
        setReady(true);
      })
      .catch(report);
    return () => {
      alive = false;
    };
  }, [api, session, report]);
  useEffect(() => {
    void refresh().catch(report);
  }, [api, session, revision]);
  useEffect(() => {
    const update = () => {
      try {
        setPending(store.current?.cronPending(session) ?? null);
      } catch (e) {
        report(e);
      }
    };
    window.addEventListener('storage', update);
    return () => window.removeEventListener('storage', update);
  }, [session, report]);
  function edit(next: Form) {
    try {
      if (!store.current) throw new Failure('submission.storage', 'Schedule storage unavailable');
      store.current.setCronDraft(session, next);
      setDraft(next);
    } catch (e) {
      report(e);
    }
  }
  const create = (retry = false) =>
    guard(async () => {
      const s = store.current;
      if (!s) throw new Failure('submission.storage', 'Schedule storage unavailable');
      const submissions = new CronSubmissions(s, browserExclusive, (sid, p) =>
        api.request(route('createSessionCron', { sessionId: sid }), p.request, {
          [ProtocolHeaders.idempotencyKey]: p.key,
        }),
      );
      const v = await submissions.send(session, retry ? undefined : request(draft));
      setCurrent(v);
      await refresh();
    });
  const mutate = (item: SessionCronView, op: 'delete' | 'run' | 'skip') =>
    guard(async () => {
      const owner = { sessionId: session, cronId: item.id };
      const value =
        op === 'delete'
          ? await api.request(route('deleteSessionCron', owner))
          : await api.request(route('decideSessionCron', owner), { action: op });
      const v = receipt(value, session, item.id);
      setCurrent(v);
      await refresh();
    });
  const page = (item: SessionCronView, before?: string) =>
    guard(async () => {
      const value = await api.request(
        route('sessionCronHistory', { sessionId: session, cronId: item.id }, before ? { before } : undefined),
      );
      validate('SessionCronFirePage', value);
      const v = value as SessionCronFirePage;
      if (v.items.some((f) => f.sessionId !== session || f.taskId !== item.id))
        throw new Failure('protocol.identity', 'Fire history belongs to another task');
      setCurrent(item);
      setHistory(v);
    });
  return {
    ready,
    busy,
    draft,
    pending,
    list,
    current,
    history,
    edit,
    create,
    mutate,
    page,
    refresh: () => guard(refresh),
  };
}
