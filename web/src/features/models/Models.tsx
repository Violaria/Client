import { Sidebar } from '../../app/Sidebar.tsx';
import { useEffect, useRef, useState } from 'react';
import type { ModelContract } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import type { Data } from '../configuration/editor.ts';
import { tagName } from '../configuration/roster.ts';
import type { Catalog } from '../configuration/schema.ts';
import { GatewayForm } from '../gateway/GatewayForm.tsx';
import { gatewayCatalog, ROUTE_NAME, routing, type Unrouted } from '../gateway/routing.ts';
import { FormDialog, Segments } from '../inspector/parts.tsx';
import { toast } from '../../app/Toast.tsx';
import { model, models } from './client.ts';
import { Gallery, tokens } from './Gallery.tsx';
import { Trial } from './Trial.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

type View = 'route' | 'trial';

/** The models a key may call at a glance, and one model's route and trial calls. */
export function Models({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [catalog, setCatalog] = useState<ModelContract[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [chosen, setChosen] = useState<ModelContract | null>(null);
  const [view, setView] = useState<View>('route');
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  // Routes are the models; an operator who configures the gateway edits them here.
  const canConfigure = api.holds('Configuration:Write');
  const [gateway, setGateway] = useState<Catalog | null>(null);
  const [unrouted, setUnrouted] = useState<Unrouted[]>([]);
  const [drafting, setDrafting] = useState<Unrouted | null>(null);

  async function load() {
    const [list, configs, waiting] = await Promise.all([
      models(api),
      canConfigure ? gatewayCatalog(api) : null,
      canConfigure ? routing(api).unrouted() : [],
    ]);
    if (!mounted.current) return;
    setCatalog(list.Items);
    setGateway(configs);
    setUnrouted(waiting);
    setLoaded(true);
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
    };
  }, [api]);

  async function choose(id: string) {
    try {
      const contract = await model(api, id);
      if (!mounted.current) return;
      setDrafting(null);
      setRenaming(null);
      setChosen(contract);
    } catch (error) {
      report(error);
    }
  }

  const overview = () => {
    setChosen(null);
    setDrafting(null);
    setRenaming(null);
  };
  const draft = (item: Unrouted) => {
    setChosen(null);
    setDrafting(item);
  };
  const enabled = catalog.filter((entry) => entry.Enabled);
  const form = (value: Data, expected: number, fresh: boolean) =>
    gateway && (
      <GatewayForm
        key={`${String(value.Id)}:${expected}`}
        api={api}
        t={t}
        report={report}
        kind="Routes"
        value={value}
        expected={expected}
        fresh={fresh}
        catalog={gateway}
        items={
          chosen ? [{ label: t('gatewayRouteRename'), icon: 'write', select: () => setRenaming(String(value.Id)) }] : []
        }
        saved={(next) => void settle(next).catch(report)}
      />
    );
  // A model is tried here by whoever may not set its route.
  const shown: View = route && gateway ? view : 'trial';
  return (
    <main className="configuration models">
      <Sidebar
        t={t}
        title={t('modelsTitle')}
        refresh={() => void load().catch(report)}
        rows={[
          { key: '\u0000all', label: t('modelsAll'), current: !chosen && !drafting, select: overview },
          ...enabled.map((entry) => ({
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
                    select: () => draft(item),
                  })),
                },
              ]
            : []),
        ]}
      />
      <section className="config-editor">
        {drafting ? (
          <>
            <h1>{String(drafting.route.Id)}</h1>
            {form(drafting.route, drafting.expected, !drafting.saved)}
          </>
        ) : chosen ? (
          <>
            <header className="model-head">
              <h1>{chosen.Model}</h1>
              {route && gateway && (
                <Segments
                  label={chosen.Model}
                  items={[
                    ['route', t('modelRoute')],
                    ['trial', t('modelTrial')],
                  ]}
                  value={view}
                  choose={setView}
                />
              )}
              <p className="model-tags">
                <span title={t('modelContext')}>
                  {tokens(chosen.ContextTokens)} + {tokens(chosen.MaxOutputTokens)}
                </span>
                {chosen.Capabilities.map((capability) => (
                  <span key={capability}>{tagName(t, capability)}</span>
                ))}
                {chosen.Aliases.map((alias) => (
                  <code key={alias}>{alias}</code>
                ))}
              </p>
            </header>
            {shown === 'route' ? (
              form(route!, Number(route!.Revision), false)
            ) : (
              <Trial key={chosen.Model} api={api} t={t} report={report} model={chosen} />
            )}
            {route && renaming !== null && (
              <FormDialog label={t('gatewayRouteRename')} close={() => setRenaming(null)}>
                <form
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
                  <div className="actions">
                    <button type="button" className="quiet" onClick={() => setRenaming(null)}>
                      {t('apiKeyCancel')}
                    </button>
                    <button
                      className="primary"
                      disabled={busy || !ROUTE_NAME.test(renaming.trim()) || renaming.trim() === route.Id}
                    >
                      {t('save')}
                    </button>
                  </div>
                </form>
              </FormDialog>
            )}
          </>
        ) : (
          <>
            <header className="model-head">
              <h1>{t('modelsAll')}</h1>
            </header>
            {loaded && !enabled.length && !unrouted.length ? (
              <Vacant icon="chip" label={t('modelsEmpty')} />
            ) : (
              <Gallery
                t={t}
                models={enabled}
                routes={(gateway?.routes ?? []) as Data[]}
                unrouted={unrouted}
                choose={(id) => void choose(id)}
                draft={draft}
              />
            )}
          </>
        )}
      </section>
    </main>
  );
}
