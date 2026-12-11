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
    [list, setList] = useState<SessionCronList>({ Items: [], Recent: [] }),
    [current, setCurrent] = useState<SessionCronView | null>(null),
    [history, setHistory] = useState<SessionCronFirePage>({ Items: [] });
  async function refresh() {
    const serial = ++epoch.current;
    const value = await api.request(route('ListSessionCrons', { SessionId: session }));
    validate('SessionCronList', value);
    const v = value as SessionCronList;
    if ([...v.Items, ...v.Recent].some((t) => t.SessionId !== session))
      throw new Failure('Protocol.Identity', 'Schedule list belongs to another Session');
    if (serial === epoch.current) {
      setList(v);
      setCurrent((old) => (old ? ([...v.Items, ...v.Recent].find((t) => t.Id === old.Id) ?? old) : null));
    }
  }
  /** Runs one command at a time; answers whether it succeeded. */
  async function guard(fn: () => Promise<void>): Promise<boolean> {
    if (gate.current) return false;
    gate.current = true;
    setBusy(true);
    try {
      await fn();
      return true;
    } catch (e) {
      report(e);
      return false;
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
      if (!store.current) throw new Failure('Submission.Storage', 'Schedule storage unavailable');
      store.current.setCronDraft(session, next);
      setDraft(next);
    } catch (e) {
      report(e);
    }
  }
  const create = (retry = false) =>
    guard(async () => {
      const s = store.current;
      if (!s) throw new Failure('Submission.Storage', 'Schedule storage unavailable');
      const submissions = new CronSubmissions(s, browserExclusive, (sid, p) =>
        api.request(route('CreateSessionCron', { SessionId: sid }), p.Request, {
          [ProtocolHeaders.IdempotencyKey]: p.Key,
        }),
      );
      const v = await submissions.send(session, retry ? undefined : request(draft));
      setCurrent(v);
      await refresh();
    });
  const mutate = (item: SessionCronView, op: 'Delete' | 'Run' | 'Skip') =>
    guard(async () => {
      const owner = { SessionId: session, CronId: item.Id };
      const value =
        op === 'Delete'
          ? await api.request(route('DeleteSessionCron', owner))
          : await api.request(route('DecideSessionCron', owner), { Action: op });
      const v = receipt(value, session, item.Id);
      setCurrent(v);
      await refresh();
    });
  const page = (item: SessionCronView, before?: string) =>
    guard(async () => {
      const value = await api.request(
        route('SessionCronHistory', { SessionId: session, CronId: item.Id }, before ? { Before: before } : undefined),
      );
      validate('SessionCronFirePage', value);
      const v = value as SessionCronFirePage;
      if (v.Items.some((f) => f.SessionId !== session || f.TaskId !== item.Id))
        throw new Failure('Protocol.Identity', 'Fire history belongs to another task');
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
