import { useEffect, useRef, useState } from 'react';
import type { TriggerView, TriggerList, TriggerHistory, TriggerPreview, TriggerFireView } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, conflicted, validate } from '../../protocol.ts';
import { parse } from '../configuration/editor.ts';
import { TriggerState, blank, form, definition, number } from './state.ts';
import type { Form, Intent } from './state.ts';
export function useTriggers(api: Api, report: (error: unknown) => void) {
  const [store] = useState(() => {
    try {
      return new TriggerState(sessionStorage, api.hostId);
    } catch (e) {
      // Unreadable trigger drafts are reported here; the page then works without a store and shows a blank draft.
      report(e);
      return null;
    }
  });
  const [book, setBook] = useState(store?.book),
    [items, setItems] = useState<TriggerView[]>([]),
    [current, setCurrent] = useState<TriggerView | null>(null),
    [history, setHistory] = useState<TriggerHistory>({ Items: [] }),
    [preview, setPreview] = useState<TriggerPreview | null>(null),
    [busy, setBusy] = useState(false),
    // Whether the last publication was refused because the trigger changed after the draft was opened.
    [conflict, setConflict] = useState(false);
  const gate = useRef(false),
    selection = useRef(book?.active ?? 'new');
  const supported = supports(api, 'ServiceTriggers');
  const draft = book?.drafts[book.active] ?? blank();
  async function guard(fn: () => Promise<void>) {
    if (gate.current) return;
    gate.current = true;
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      report(e);
    } finally {
      setBook(store?.book);
      gate.current = false;
      setBusy(false);
    }
  }
  async function refresh() {
    const value = await api.request(route('ListTriggers'));
    validate('TriggerList', value);
    setItems((value as TriggerList).Items);
    const key = selection.current;
    if (key !== 'new') await load(key, false);
  }
  async function load(key: string, select: boolean) {
    if (!store) return;
    if (select) {
      selection.current = key;
      setPreview(null);
      setHistory({ Items: [] });
    }
    if (key === 'new') {
      setCurrent(null);
      store.select(key, blank());
      setBook(store.book);
      return;
    }
    const value = await api.request(route('GetTrigger', { TriggerId: key }));
    validate('TriggerView', value);
    const view = value as TriggerView;
    if (view.Definition.Id !== key) throw new Failure('Protocol.Identity', 'Unexpected trigger');
    if (selection.current !== key) return;
    setCurrent(view);
    if (select || store.book.active !== key) store.select(key, form(view));
    setBook(store.book);
    await page(key);
  }
  async function page(key: string, before?: string) {
    const value = await api.request(
      route('TriggerHistory', { TriggerId: key }, before ? { Before: before } : undefined),
    );
    validate('TriggerHistory', value);
    const history = value as TriggerHistory;
    if (history.Items.some((f) => f.TriggerId !== key))
      throw new Failure('Protocol.Identity', 'History belongs to another trigger');
    if (selection.current === key) setHistory(history);
  }
  useEffect(() => {
    if (supported) void guard(refresh);
  }, [api, supported]);
  function edit(next: Form) {
    try {
      store?.edit(next);
      setBook(store?.book);
    } catch (e) {
      report(e);
    }
  }
  function event(key: string, payload: string) {
    try {
      if (store) store.save({ ...store.book, eventKey: key, payload });
      setBook(store?.book);
    } catch (e) {
      report(e);
    }
  }
  async function mutate(intent: Intent) {
    if (!store) throw new Failure('Config.Storage', 'No trigger storage');
    await store.submit((target, body) => api.request(target, body), intent);
    await refresh();
  }
  const publish = () =>
    guard(async () => {
      setConflict(false);
      const d = definition(draft);
      try {
        await mutate({ operation: 'PublishTrigger', body: { Definition: d, ExpectedVersion: number(draft.expected) } });
      } catch (error) {
        // A refused revision is explained beside the draft with its rebase action.
        if (!conflicted(error)) throw error;
        setConflict(true);
        return;
      }
      await load(d.Id, true);
    });
  /** Moves the draft onto the trigger's current revision and state version, keeping every edit. */
  const rebase = () =>
    guard(async () => {
      const value = await api.request(route('GetTrigger', { TriggerId: draft.id }));
      validate('TriggerView', value);
      const view = value as TriggerView;
      if (view.Definition.Id !== draft.id) throw new Failure('Protocol.Identity', 'Unexpected trigger');
      const latest = form(view);
      edit({ ...draft, revision: latest.revision, expected: latest.expected });
      setCurrent(view);
      setConflict(false);
    });
  const inspect = () =>
    guard(async () => {
      const value = await api.request(route('PreviewTrigger'), {
        Definition: definition(draft),
        AfterUnixMs: Date.now(),
      });
      validate('TriggerPreview', value);
      setPreview(value as TriggerPreview);
    });
  const change = (state: string) =>
    guard(async () => {
      if (current)
        await mutate({
          operation: 'SetTriggerState',
          triggerId: current.Definition.Id,
          body: { ExpectedVersion: current.Version, State: state },
        });
    });
  const deliver = () =>
    guard(async () => {
      if (!current || !book || current.Definition.Schedule.Kind !== 'Event') return;
      const body = {
        Revision: current.Definition.Revision,
        Name: current.Definition.Schedule.Name,
        IdempotencyKey: book.eventKey,
        Payload: parse(book.payload),
      };
      validate('TriggerEventRequest', body);
      await mutate({ operation: 'DeliverTriggerEvent', triggerId: current.Definition.Id, body });
    });
  const decide = (fire: TriggerFireView, decision: string) =>
    guard(() =>
      mutate({
        operation: 'DecideTriggerFire',
        triggerId: fire.TriggerId,
        fireId: fire.Id,
        body: { Decision: decision },
      }),
    );
  const retry = () =>
    guard(async () => {
      if (!store) return;
      await store.submit((target, body) => api.request(target, body));
      await refresh();
    });
  const revise = () => {
    if (current) edit(form(current));
  };
  const detail = (fire: TriggerFireView) =>
    guard(async () => {
      const value = await api.request(route('TriggerFire', { TriggerId: fire.TriggerId, FireId: fire.Id }));
      validate('TriggerFireView', value);
      const result = value as TriggerFireView;
      if (result.TriggerId !== fire.TriggerId || result.Id !== fire.Id)
        throw new Failure('Protocol.Identity', 'Unexpected occurrence');
      if (selection.current === fire.TriggerId)
        setHistory((old) => ({ ...old, Items: old.Items.map((f) => (f.Id === fire.Id ? result : f)) }));
    });
  return {
    supported,
    book,
    draft,
    items,
    current,
    history,
    preview,
    busy: busy || !store,
    edit,
    event,
    publish,
    conflict,
    rebase,
    inspect,
    change,
    deliver,
    decide,
    retry,
    revise,
    detail,
    refresh: () => guard(refresh),
    select: (key: string) => guard(() => load(key, true)),
    page: () => guard(() => page(selection.current, history.NextCursor)),
  };
}
