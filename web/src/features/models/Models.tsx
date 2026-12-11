import { Sidebar } from '../../app/Sidebar.tsx';
import { useEffect, useRef, useState } from 'react';
import type { ModelCall, ModelCallPreview, ModelContract } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { formatDate, stateText } from '../../l10n.ts';
import { randomId } from '../../id.ts';
import { Controls } from './Controls.tsx';
import type { Data } from '../configuration/editor.ts';
import { tagName } from '../configuration/roster.ts';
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
  return (call.Output?.Blocks ?? [])
    .map((block) => block.Text ?? '')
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
  const canCall = api.holds('Calls:Write');
  const canRead = api.holds('Calls:Read');
  // Routes are the models; an operator who configures the gateway edits them here.
  const canConfigure = api.holds('Configuration:Write');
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
    setCatalog(list.Items);
    if (page) setHistory(page.Items);
    setGateway(configs);
    setUnrouted(waiting);
  }
  const route = chosen && gateway?.routes?.find((item) => item.Id === chosen.Model);
  /** After a save the route opens where it is listed: above when switched on, below when switched off. */
  async function settle(value: Data) {
    const [list, configs, waiting] = await Promise.all([models(api), gatewayCatalog(api), routing(api).unrouted()]);
    if (!mounted.current) return;
    setCatalog(list.Items);
    setGateway(configs);
    setUnrouted(waiting);
    if (value.Enabled === false) {
      setChosen(null);
      setDrafting(waiting.find((item) => item.route.Id === value.Id) ?? null);
    } else await choose(String(value.Id));
  }
  // The new name while a route is being renamed.
  const [renaming, setRenaming] = useState<string | null>(null);
  async function rename(current: Data, name: string) {
    setBusy(true);
    try {
      const renamed = await routing(api).rename(current, name);
      setRenaming(null);
      toast(t('gatewayRouteRenamed', { Name: name }));
      await load();
      await choose(String(renamed.Id));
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

  const controls = chosen ? controlValues(chosen.Controls, fields) : null;
  const last = history.find((call) => call.Status === 'Completed' && call.Model.Route.Id === chosen?.Model);
  const request = () => callRequest(message, system, controls ?? {}, continueLast && last ? last.Id : undefined);

  async function follow(call: ModelCall) {
    following.current?.abort();
    const controller = new AbortController();
    following.current = controller;
    setRunning(call);
    setOutput('');
    try {
      await api.followCall(call.Id, controller.signal, (event) => {
        if (!mounted.current) return;
        if (event.Delta?.Kind === 'Text' && event.Delta.Text) {
          setOutput((text) => text + event.Delta!.Text);
        } else if (event.Call) {
          setRunning(event.Call);
          if (event.Kind !== 'Call.Accepted' && event.Kind !== 'Output.Delta') setOutput(outputText(event.Call));
        }
      });
    } finally {
      if (following.current === controller) following.current = null;
    }
    if (mounted.current && canRead) setHistory((await calls(api)).Items);
  }

  async function send(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!chosen || !controls) return;
    setBusy(true);
    try {
      pendingKey.current ??= randomId();
      const call = await createCall(api, chosen.Model, pendingKey.current, request());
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
      setPreview(await previewCall(api, chosen.Model, request()));
    } catch (error) {
      report(error);
    }
  }
  async function cancel(id: string) {
    try {
      await cancelCall(api, id);
      if (canRead) setHistory((await calls(api)).Items);
    } catch (error) {
      report(error);
    }
  }

  return (
    <main className="configuration models">
      <Sidebar
        t={t}
        title={t('modelsTitle')}
        refresh={() => void load().catch(report)}
        rows={[
          ...catalog
            .filter((entry) => entry.Enabled)
            .map((entry) => ({
              key: entry.Model,
              label: entry.Model,
              current: chosen?.Model === entry.Model,
              select: () => void choose(entry.Model),
            })),
          ...(unrouted.length
            ? [
                {
                  key: '\u0000unrouted',
                  label: t('gatewayUnrouted', { Count: unrouted.length }),
                  items: unrouted.map((item) => ({
                    key: `\u0000${String(item.route.Id)}`,
                    label: String(item.route.Id),
                    current: drafting?.route.Id === item.route.Id,
                    select: () => {
                      setChosen(null);
                      setDrafting(item);
                    },
                  })),
                },
              ]
            : []),
        ]}
      >
        {!catalog.length && <p>{t('modelsEmpty')}</p>}
      </Sidebar>
      <section className="config-editor">
        {drafting && gateway ? (
          <>
            <h1>{String(drafting.route.Id)}</h1>
            <GatewayForm
              api={api}
              t={t}
              report={report}
              kind="Routes"
              key={`${String(drafting.route.Id)}:${drafting.expected}`}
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
            <h1>{chosen.Model}</h1>
            <dl className="health-indicators model-facts">
              <div>
                <dt>{t('fieldCapabilities')}</dt>
                <dd>{chosen.Capabilities.map((capability) => tagName(t, capability)).join(' · ')}</dd>
              </div>
              <div>
                <dt>{t('modelNames')}</dt>
                <dd>{chosen.Aliases.join(', ') || '—'}</dd>
              </div>
              <div>
                <dt>{t('modelContext')}</dt>
                <dd>{chosen.ContextTokens.toLocaleString()}</dd>
              </div>
              <div>
                <dt>{t('maxOutputTokens')}</dt>
                <dd>{chosen.MaxOutputTokens.toLocaleString()}</dd>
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
                  disabled={busy || !ROUTE_NAME.test(renaming.trim()) || renaming.trim() === route.Id}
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
                kind="Routes"
                value={route}
                expected={Number(route.Revision)}
                catalog={gateway}
                heading={<h3>{t('modelRoute')}</h3>}
                key={`${String(route.Id)}:${String(route.Revision)}`}
                actions={
                  renaming === null && (
                    <button type="button" className="quiet" onClick={() => setRenaming(String(route.Id))}>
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
                <Controls t={t} controls={chosen.Controls} fields={fields} setFields={setFields} />
                {last && (
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={continueLast}
                      onChange={(event) => setContinueLast(event.target.checked)}
                    />
                    {t('callContinue', { Call: shortCall(last.Id) })}
                  </label>
                )}
                <div className="actions">
                  <button className="primary" disabled={busy || !controls || !message.trim()}>
                    {t('callSend')}
                  </button>
                  <button type="button" disabled={!controls || !message.trim()} onClick={() => void showPreview()}>
                    {t('callPreview')}
                  </button>
                  {running && !['Completed', 'Failed', 'Cancelled', 'Unknown'].includes(running.Status) && (
                    <button type="button" onClick={() => void cancel(running.Id)}>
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
                  {running.Id} · {stateText(t, running.Status)}
                </h2>
                <pre>{output}</pre>
                {running.Error && <p role="alert">{running.Error.Code}</p>}
              </section>
            )}
            {preview && (
              <section>
                <h2>{t('callPreview')}</h2>
                {preview.Candidates.map((candidate, index) => (
                  <pre key={index}>{JSON.stringify(candidate, null, 2)}</pre>
                ))}
              </section>
            )}
          </>
        )}
        {canRead && chosen && history.some((call) => call.Model.Route.Id === chosen.Model) && (
          <section>
            <h2>{t('callRecent')}</h2>
            <ul className="call-list index-list">
              {history
                .filter((call) => call.Model.Route.Id === chosen.Model)
                .slice(0, RECENT_CALLS)
                .map((call) => (
                  <li key={call.Id}>
                    <button
                      aria-expanded={shown?.Id === call.Id}
                      title={call.Id}
                      onClick={() => setShown(shown?.Id === call.Id ? null : call)}
                    >
                      <span className="call-route">{call.Model.Route.Id}</span>
                      <span>{stateText(t, call.Status)}</span>
                      <time>{formatDate(call.CreatedAt)}</time>
                      <code>{shortCall(call.Id)}</code>
                    </button>
                    {shown?.Id === call.Id && <pre>{outputText(call) || call.Error?.Code || '—'}</pre>}
                  </li>
                ))}
            </ul>
          </section>
        )}
      </section>
    </main>
  );
}
