import { useEffect, useRef, useState } from 'react';
import type { ModelCall, ModelCallPreview, ModelContract } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { formatDate, stateText } from '../../l10n.ts';
import { randomId } from '../../id.ts';
import { Controls } from './Controls.tsx';
import type { Data } from '../configuration/editor.ts';
import type { Catalog } from '../configuration/schema.ts';
import { GatewayForm } from '../gateway/GatewayForm.tsx';
import { gatewayCatalog, ROUTE_NAME, routing, type Unrouted } from '../gateway/routing.ts';
import { toast } from '../../app/Toast.tsx';
import { callRequest, calls, cancelCall, controlValues, createCall, model, models, previewCall } from './client.ts';

/** How many of the chosen model's latest calls the page lists. */
const RECENT_CALLS = 5;

/** The first eight characters of a call ID after its `call_` prefix; the full ID stays in the row title. */
const shortCall = (id: string) => id.replace(/^call_/, '').slice(0, 8);

/** The text blocks of a call's output. */
function outputText(call: ModelCall): string {
  return (call.output?.blocks ?? [])
    .map((block) => block.text ?? '')
    .filter(Boolean)
    .join('\n');
}

/**
 * The models a key may call, one model's contract, a console that calls it and streams its output, and the caller's
 * calls. A call keeps its idempotency key until it is accepted, so sending it again after a lost response returns the
 * call the Host accepted.
 */
export function Models({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [catalog, setCatalog] = useState<ModelContract[]>([]);
  const [chosen, setChosen] = useState<ModelContract | null>(null);
  const [fields, setFields] = useState<Record<string, string>>({});
  const [system, setSystem] = useState('');
  const [message, setMessage] = useState('');
  const [continueLast, setContinueLast] = useState(false);
  const [output, setOutput] = useState('');
  const [running, setRunning] = useState<ModelCall | null>(null);
  const [history, setHistory] = useState<ModelCall[]>([]);
  const [shown, setShown] = useState<ModelCall | null>(null);
  const [preview, setPreview] = useState<ModelCallPreview | null>(null);
  const [busy, setBusy] = useState(false);
  // The key of the call being sent: kept until the Host answers, so a retry repeats the same call.
  const pendingKey = useRef<string | null>(null);
  const following = useRef<AbortController | null>(null);
  const mounted = useRef(true);
  const canCall = api.holds('calls:write');
  const canRead = api.holds('calls:read');
  // Routes are the models; an operator who configures the gateway edits them here.
  const canConfigure = api.holds('configuration:write');
  const [gateway, setGateway] = useState<Catalog | null>(null);
  const [unrouted, setUnrouted] = useState<Unrouted[]>([]);
  const [drafting, setDrafting] = useState<Unrouted | null>(null);

  async function load() {
    const [list, page, configs, waiting] = await Promise.all([
      models(api),
      canRead ? calls(api) : null,
      canConfigure ? gatewayCatalog(api) : null,
      canConfigure ? routing(api).unrouted() : [],
    ]);
    if (!mounted.current) return;
    setCatalog(list.items);
    if (page) setHistory(page.items);
    setGateway(configs);
    setUnrouted(waiting);
  }
  const route = chosen && gateway?.routes?.find((item) => item.id === chosen.model);
  /** After a save the route opens where it is listed: above when switched on, below when switched off. */
  async function settle(value: Data) {
    const [list, configs, waiting] = await Promise.all([models(api), gatewayCatalog(api), routing(api).unrouted()]);
    if (!mounted.current) return;
    setCatalog(list.items);
    setGateway(configs);
    setUnrouted(waiting);
    if (value.enabled === false) {
      setChosen(null);
      setDrafting(waiting.find((item) => item.route.id === value.id) ?? null);
    } else await choose(String(value.id));
  }
  // The new name while a route is being renamed.
  const [renaming, setRenaming] = useState<string | null>(null);
  async function rename(current: Data, name: string) {
    setBusy(true);
    try {
      const renamed = await routing(api).rename(current, name);
      setRenaming(null);
      toast(t('gatewayRouteRenamed', { name }));
      await load();
      await choose(String(renamed.id));
    } catch (error) {
      report(error);
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  useEffect(() => {
    mounted.current = true;
    load().catch(report);
    return () => {
      mounted.current = false;
      following.current?.abort();
    };
  }, [api]);

  async function choose(id: string) {
    try {
      const contract = await model(api, id);
      if (!mounted.current) return;
      setDrafting(null);
      setRenaming(null);
      setChosen(contract);
      setFields({});
      setPreview(null);
      setContinueLast(false);
    } catch (error) {
      report(error);
    }
  }

  const controls = chosen ? controlValues(chosen.controls, fields) : null;
  const last = history.find((call) => call.status === 'completed' && call.model.route.id === chosen?.model);
  const request = () => callRequest(message, system, controls ?? {}, continueLast && last ? last.id : undefined);

  async function follow(call: ModelCall) {
    following.current?.abort();
    const controller = new AbortController();
    following.current = controller;
    setRunning(call);
    setOutput('');
    try {
      await api.followCall(call.id, controller.signal, (event) => {
        if (!mounted.current) return;
        if (event.delta?.kind === 'text' && event.delta.text) {
          setOutput((text) => text + event.delta!.text);
        } else if (event.call) {
          setRunning(event.call);
          if (event.kind !== 'call.accepted' && event.kind !== 'output.delta') setOutput(outputText(event.call));
        }
      });
    } finally {
      if (following.current === controller) following.current = null;
    }
    if (mounted.current && canRead) setHistory((await calls(api)).items);
  }

  async function send(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!chosen || !controls) return;
    setBusy(true);
    try {
      pendingKey.current ??= randomId();
      const call = await createCall(api, chosen.model, pendingKey.current, request());
      pendingKey.current = null;
      setMessage('');
      await follow(call);
    } catch (error) {
      report(error);
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  async function showPreview() {
    if (!chosen || !controls) return;
    try {
      setPreview(await previewCall(api, chosen.model, request()));
    } catch (error) {
      report(error);
    }
  }
  async function cancel(id: string) {
    try {
      await cancelCall(api, id);
      if (canRead) setHistory((await calls(api)).items);
    } catch (error) {
      report(error);
    }
  }

  return (
    <main className="configuration models">
      <aside className="model-index" aria-labelledby="model-index-title">
        <div className="section-head">
          <h2 id="model-index-title">{t('modelsTitle')}</h2>
          <button
            className="model-refresh"
            aria-label={t('refresh')}
            title={t('refresh')}
            onClick={() => void load().catch(report)}
          >
            <svg
              viewBox="0 0 24 24"
              aria-hidden="true"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.7"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M20 10a8 8 0 1 0-1.5 7.1M20 4v6h-6" />
            </svg>
          </button>
        </div>
        {!catalog.length && <p>{t('modelsEmpty')}</p>}
        <div className="model-list">
          {catalog
            .filter((entry) => entry.enabled)
            .map((entry) => (
              <button
                key={entry.model}
                aria-current={chosen?.model === entry.model || undefined}
                onClick={() => void choose(entry.model)}
              >
                <span>{entry.model}</span>
              </button>
            ))}
        </div>
        {unrouted.length > 0 && (
          <div className="unrouted">
            <h4>{t('gatewayUnrouted', { count: unrouted.length })}</h4>
            {unrouted.map((item) => (
              <button
                type="button"
                key={String(item.route.id)}
                aria-current={drafting?.route.id === item.route.id || undefined}
                onClick={() => {
                  setChosen(null);
                  setDrafting(item);
                }}
              >
                <span>{String(item.route.id)}</span>
                <span className="muted">{String((item.binding.instance as Data | undefined)?.id ?? '')}</span>
              </button>
            ))}
          </div>
        )}
      </aside>
      <section className="config-editor">
        {drafting && gateway ? (
          <>
            <h1>{String(drafting.route.id)}</h1>
            <GatewayForm
              api={api}
              t={t}
              report={report}
              kind="routes"
              key={`${String(drafting.route.id)}:${drafting.expected}`}
              value={drafting.route}
              expected={drafting.expected}
              fresh={!drafting.saved}
              catalog={gateway}
              heading={<h3>{t('modelRoute')}</h3>}
              saved={(value) => void settle(value).catch(report)}
            />
          </>
        ) : !chosen ? (
          <p>{t('modelsChoose')}</p>
        ) : (
          <>
            <h1>{chosen.model}</h1>
            <dl className="health-indicators model-facts">
              <div>
                <dt>{t('fieldCapabilities')}</dt>
                <dd>
                  {chosen.capabilities
                    .map((capability) =>
                      capability === 'chat'
                        ? t('groupConversation')
                        : capability === 'tools'
                          ? t('columnTools')
                          : capability === 'reasoning'
                            ? t('reasoning')
                            : capability,
                    )
                    .join(' · ')}
                </dd>
              </div>
              <div>
                <dt>{t('modelNames')}</dt>
                <dd>{chosen.aliases.join(', ') || '—'}</dd>
              </div>
              <div>
                <dt>{t('modelContext')}</dt>
                <dd>{chosen.contextTokens.toLocaleString()}</dd>
              </div>
              <div>
                <dt>{t('maxOutputTokens')}</dt>
                <dd>{chosen.maxOutputTokens.toLocaleString()}</dd>
              </div>
            </dl>
            {route && gateway && renaming !== null && (
              <form
                className="route-rename"
                onSubmit={(event) => {
                  event.preventDefault();
                  void rename(route, renaming.trim());
                }}
              >
                <label>
                  {t('gatewayRouteNewName')}
                  <input
                    value={renaming}
                    autoFocus
                    pattern={ROUTE_NAME.source}
                    onChange={(event) => setRenaming(event.target.value)}
                  />
                </label>
                <button
                  className="primary"
                  disabled={busy || !ROUTE_NAME.test(renaming.trim()) || renaming.trim() === route.id}
                >
                  {t('gatewayRouteRename')}
                </button>
                <button type="button" className="quiet" onClick={() => setRenaming(null)}>
                  {t('apiKeyCancel')}
                </button>
              </form>
            )}
            {route && gateway && (
              <GatewayForm
                api={api}
                t={t}
                report={report}
                kind="routes"
                value={route}
                expected={Number(route.revision)}
                catalog={gateway}
                heading={<h3>{t('modelRoute')}</h3>}
                key={`${String(route.id)}:${String(route.revision)}`}
                actions={
                  renaming === null && (
                    <button type="button" className="quiet" onClick={() => setRenaming(String(route.id))}>
                      {t('gatewayRouteRename')}
                    </button>
                  )
                }
                saved={(value) => void settle(value).catch(report)}
              />
            )}
            {canCall ? (
              <form onSubmit={(event) => void send(event)}>
                <label>
                  {t('callSystem')}
                  <textarea value={system} onChange={(event) => setSystem(event.target.value)} />
                </label>
                <label>
                  {t('message')}
                  <textarea value={message} onChange={(event) => setMessage(event.target.value)} required />
                </label>
                <Controls t={t} controls={chosen.controls} fields={fields} setFields={setFields} />
                {last && (
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={continueLast}
                      onChange={(event) => setContinueLast(event.target.checked)}
                    />
                    {t('callContinue', { call: shortCall(last.id) })}
                  </label>
                )}
                <div className="actions">
                  <button className="primary" disabled={busy || !controls || !message.trim()}>
                    {t('callSend')}
                  </button>
                  <button type="button" disabled={!controls || !message.trim()} onClick={() => void showPreview()}>
                    {t('callPreview')}
                  </button>
                  {running && !['completed', 'failed', 'cancelled', 'unknown'].includes(running.status) && (
                    <button type="button" onClick={() => void cancel(running.id)}>
                      {t('callCancel')}
                    </button>
                  )}
                </div>
              </form>
            ) : (
              <p className="muted">{t('callsNotAllowed')}</p>
            )}
            {running && (
              <section className="call-output" aria-live="polite">
                <h2>
                  {running.id} · {stateText(t, running.status)}
                </h2>
                <pre>{output}</pre>
                {running.error && <p role="alert">{running.error.code}</p>}
              </section>
            )}
            {preview && (
              <section>
                <h2>{t('callPreview')}</h2>
                {preview.candidates.map((candidate, index) => (
                  <pre key={index}>{JSON.stringify(candidate, null, 2)}</pre>
                ))}
              </section>
            )}
          </>
        )}
        {canRead && chosen && history.some((call) => call.model.route.id === chosen.model) && (
          <section>
            <h2>{t('callRecent')}</h2>
            <ul className="call-list index-list">
              {history
                .filter((call) => call.model.route.id === chosen.model)
                .slice(0, RECENT_CALLS)
                .map((call) => (
                  <li key={call.id}>
                    <button
                      aria-expanded={shown?.id === call.id}
                      title={call.id}
                      onClick={() => setShown(shown?.id === call.id ? null : call)}
                    >
                      <span className="call-route">{call.model.route.id}</span>
                      <span>{stateText(t, call.status)}</span>
                      <time>{formatDate(call.createdAt)}</time>
                      <code>{shortCall(call.id)}</code>
                    </button>
                    {shown?.id === call.id && <pre>{outputText(call) || call.error?.code || '—'}</pre>}
                  </li>
                ))}
            </ul>
          </section>
        )}
      </section>
    </main>
  );
}
