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
    [history, setHistory] = useState<TriggerHistory>({ items: [] }),
    [preview, setPreview] = useState<TriggerPreview | null>(null),
    [busy, setBusy] = useState(false),
    // Whether the last publication was refused because the trigger changed after the draft was opened.
    [conflict, setConflict] = useState(false);
  const gate = useRef(false),
    selection = useRef(book?.active ?? 'new');
  const supported = supports(api, 'serviceTriggers');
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
    const value = await api.request(route('listTriggers'));
    validate('TriggerList', value);
    setItems((value as TriggerList).items);
    const key = selection.current;
    if (key !== 'new') await load(key, false);
  }
  async function load(key: string, select: boolean) {
    if (!store) return;
    if (select) {
      selection.current = key;
      setPreview(null);
      setHistory({ items: [] });
    }
    if (key === 'new') {
      setCurrent(null);
      store.select(key, blank());
      setBook(store.book);
      return;
    }
    const value = await api.request(route('getTrigger', { triggerId: key }));
    validate('TriggerView', value);
    const view = value as TriggerView;
    if (view.definition.id !== key) throw new Failure('protocol.identity', 'Unexpected trigger');
    if (selection.current !== key) return;
    setCurrent(view);
    if (select || store.book.active !== key) store.select(key, form(view));
    setBook(store.book);
    await page(key);
  }
  async function page(key: string, before?: string) {
    const value = await api.request(route('triggerHistory', { triggerId: key }, before ? { before } : undefined));
    validate('TriggerHistory', value);
    const history = value as TriggerHistory;
    if (history.items.some((f) => f.triggerId !== key))
      throw new Failure('protocol.identity', 'History belongs to another trigger');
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
    if (!store) throw new Failure('config.storage', 'No trigger storage');
    await store.submit((target, body) => api.request(target, body), intent);
    await refresh();
  }
  const publish = () =>
    guard(async () => {
      setConflict(false);
      const d = definition(draft);
      try {
        await mutate({ operation: 'publishTrigger', body: { definition: d, expectedVersion: number(draft.expected) } });
      } catch (error) {
        // A refused revision is explained beside the draft with its rebase action.
        if (!conflicted(error)) throw error;
        setConflict(true);
        return;
      }
      await load(d.id, true);
    });
  /** Moves the draft onto the trigger's current revision and state version, keeping every edit. */
  const rebase = () =>
    guard(async () => {
      const value = await api.request(route('getTrigger', { triggerId: draft.id }));
      validate('TriggerView', value);
      const view = value as TriggerView;
      if (view.definition.id !== draft.id) throw new Failure('protocol.identity', 'Unexpected trigger');
      const latest = form(view);
      edit({ ...draft, revision: latest.revision, expected: latest.expected });
      setCurrent(view);
      setConflict(false);
    });
  const inspect = () =>
    guard(async () => {
      const value = await api.request(route('previewTrigger'), {
        definition: definition(draft),
        afterUnixMs: Date.now(),
      });
      validate('TriggerPreview', value);
      setPreview(value as TriggerPreview);
    });
  const change = (state: string) =>
    guard(async () => {
      if (current)
        await mutate({
          operation: 'setTriggerState',
          triggerId: current.definition.id,
          body: { expectedVersion: current.version, state },
        });
    });
  const deliver = () =>
    guard(async () => {
      if (!current || !book || current.definition.schedule.kind !== 'event') return;
      const body = {
        revision: current.definition.revision,
        name: current.definition.schedule.name,
        idempotencyKey: book.eventKey,
        payload: parse(book.payload),
      };
      validate('TriggerEventRequest', body);
      await mutate({ operation: 'deliverTriggerEvent', triggerId: current.definition.id, body });
    });
  const decide = (fire: TriggerFireView, decision: string) =>
    guard(() =>
      mutate({ operation: 'decideTriggerFire', triggerId: fire.triggerId, fireId: fire.id, body: { decision } }),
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
      const value = await api.request(route('triggerFire', { triggerId: fire.triggerId, fireId: fire.id }));
      validate('TriggerFireView', value);
      const result = value as TriggerFireView;
      if (result.triggerId !== fire.triggerId || result.id !== fire.id)
        throw new Failure('protocol.identity', 'Unexpected occurrence');
      if (selection.current === fire.triggerId)
        setHistory((old) => ({ ...old, items: old.items.map((f) => (f.id === fire.id ? result : f)) }));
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
    page: () => guard(() => page(selection.current, history.nextCursor)),
  };
}
