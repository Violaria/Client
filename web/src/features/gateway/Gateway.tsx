import { Sidebar } from '../../app/Sidebar.tsx';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import type { GatewayInstanceStatus, GatewayHealthView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { equal, type Data } from '../configuration/editor.ts';
import { useCoverage } from './Billing.tsx';
import { PriceBook } from './PriceBook.tsx';
import { Usage } from './Usage.tsx';
import { timestamp } from './usage.ts';
import { kinds, send, initialConfiguration, testFault, testInstance } from './client.ts';
import type { Kind } from './client.ts';
import { problems, reach, reachKeys } from './health.ts';
import { Icon } from '../../app/Menu.tsx';
import { FormDialog, Segments } from '../inspector/parts.tsx';
import { toast } from '../../app/Toast.tsx';
import { gatewayCatalog, listAll, routing, type Routing } from './routing.ts';
import { TensorTrial, TensorFields, contractOf } from './TensorTrial.tsx';
import { DecisionTrial, MusicTrial, trialOf } from './Trials.tsx';
import { ModelChange } from './ModelChange.tsx';
import { GatewayForm } from './GatewayForm.tsx';
import type { Catalog } from '../configuration/schema.ts';
import {
  bindingFor,
  naturalOrder,
  rosterTags,
  suggestedName,
  suggestedTags,
  tagName,
  toggledTags,
  type Bound,
  type Roster,
} from '../configuration/roster.ts';
import { inUseMessage } from '../configuration/deletion.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

/** The gateway's own kinds: how calls reach the backend instances. Instances, bindings and recipes are edited elsewhere. */
// Instance policies and prices are edited on the instance page, routes on the Models page.
const accessKinds = kinds.filter((kind) => ['Policies', 'Quotas', 'Consumers'].includes(kind));
// Every kind the page edits to the message that names it.
const labels: Partial<Record<Kind, Parameters<Translate>[0]>> = {
  Routes: 'gatewayRoutes',
  Policies: 'gatewayPolicies',
  Consumers: 'gatewayConsumers',
  Quotas: 'gatewayQuotas',
  InstancePolicies: 'gatewayInstancePolicies',
  Prices: 'gatewayPrices',
};
export { operationId } from './client.ts';
type Props = { api: Api; t: Translate; report: (error: unknown) => void };

/** Whether a saved backend instance can be reached, the models it listed, and connecting them. */
export function InstanceStatus({
  api,
  t,
  report,
  instance,
  roster,
  tiles,
  parts,
  models: shown = true,
  observed,
}: {
  instance: { Id: string; Revision: number };
  roster?: Roster | undefined;
  /** Indicator tiles the page shows before the connection, such as the driver and the API key. */
  tiles?: ReactNode;
  /** Chooses between the parts of the instance; its models are one of them. */
  parts?: ReactNode;
  models?: boolean | undefined;
  /** Takes what a test found. */
  observed?: (result: unknown) => void;
} & Props) {
  const [status, setStatus] = useState<GatewayInstanceStatus | null>(null),
    [health, setHealth] = useState<GatewayHealthView | null>(null),
    [busy, setBusy] = useState(false),
    [fault, setFault] = useState(''),
    [picking, setPicking] = useState(false),
    [filter, setFilter] = useState('');
  const coverage = useCoverage(api, instance.Id, roster?.driver?.Id, roster?.catalog);
  const picker = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (picking) picker.current?.showModal();
    else picker.current?.close();
  }, [picking]);
  const routes = useMemo(() => routing(api), [api]);
  // A test asks the instance for its model list, which the Host keeps for this revision.
  async function load(test = false) {
    setBusy(true);
    try {
      if (test)
        await testInstance(api, instance).then(
          (result) => {
            setFault('');
            observed?.(result);
          },
          (error: unknown) => setFault(testFault(t, error)),
        );
      const [state, view] = await Promise.all([
        send<GatewayInstanceStatus>(api, { operation: 'Instances/Status', input: { Instance: instance } }),
        send<GatewayHealthView>(api, { operation: 'Health/Read', input: { Instance: instance } }),
      ]);
      setStatus(state);
      setHealth(view);
      return { state, view };
    } catch (error) {
      report(error);
      return null;
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    // A revision without a model list, such as a new or changed instance, is tested once.
    void load().then((read) => {
      if (read && read.state.Ready && !read.view.Models) void load(true);
    });
  }, [instance.Id, instance.Revision]);
  const issues = problems(status, t);
  const state = reach(issues.length > 0, health);
  const now = health?.ObservedAtUnixMs ?? 0;
  const models = health?.Models;
  const wanted = filter.trim().toLowerCase();
  const listed = [...(models ?? [])].sort(naturalOrder).filter((model) => model.toLowerCase().includes(wanted));
  return (
    <section className="gateway-instance">
      <dl className="health-indicators instance-facts">
        {tiles}
        <div className="connection-tile">
          <dt>{t('gatewayConnection')}</dt>
          <dd>
            {status && health && (
              <span className={`connection-state ${state}`}>
                <span className="connection-dot" aria-hidden="true" />
                {t(reachKeys[state])}
              </span>
            )}
            <button
              type="button"
              className="icon-button"
              aria-label={t('gatewayTestConnection')}
              title={busy ? t('gatewayTesting') : t('gatewayTestConnection')}
              aria-busy={busy}
              disabled={busy || !!issues.length}
              onClick={() => void load(true)}
            >
              <Icon name="refresh" />
            </button>
          </dd>
          {fault && !busy && state !== 'reachable' && <dd className="connection-fault">{fault}</dd>}
          {health?.LastProbeAtUnixMs !== undefined && (
            <dd className="muted connection-time">
              {t('gatewayLastTest', { Time: timestamp(health.LastProbeAtUnixMs, t) })}
            </dd>
          )}
        </div>
      </dl>
      {parts}
      {status && health && (
        <div className="gateway-connection">
          {issues.map((text) => (
            <p key={text}>{text}</p>
          ))}
          {health.Successful + health.Failed > 0 && (
            <p>{t('gatewayRecentCalls', { Succeeded: String(health.Successful), Failed: String(health.Failed) })}</p>
          )}
          {health.CooldownUntilUnixMs !== undefined && health.CooldownUntilUnixMs > now && (
            <p>{t('gatewayCooldownUntil', { Time: timestamp(health.CooldownUntilUnixMs, t) })}</p>
          )}
          {health.CircuitEnabled && health.Circuit !== 'Closed' && <p>{t('gatewayCircuitOpenNote')}</p>}
          {roster && shown && (
            <ul className="bound-list">
              {roster.bound
                .toSorted((a, b) => naturalOrder(a.Id, b.Id))
                .map((item) => (
                  <BoundRow
                    priced={coverage?.(item.model)}
                    key={`${item.kind}:${item.Id}`}
                    api={api}
                    t={t}
                    report={report}
                    discovered={models ?? []}
                    item={item}
                    roster={roster}
                    routes={routes}
                  />
                ))}
              <li>
                <button
                  type="button"
                  className="bound-add"
                  disabled={!models?.length}
                  onClick={() => {
                    setFilter('');
                    setPicking(true);
                  }}
                >
                  <Icon name="plus" />
                  {t('gatewayConnectModel')}
                </button>
              </li>
            </ul>
          )}
        </div>
      )}
      <dialog ref={picker} className="branch-dialog model-picker" onClose={() => setPicking(false)}>
        {picking && models && (
          <>
            <h3>
              {t('gatewayModels', { Count: models.length })}
              {health?.ModelsObservedAtUnixMs !== undefined && (
                <span className="muted">
                  {' '}
                  · {t('gatewayModelsObserved', { Time: timestamp(health.ModelsObservedAtUnixMs, t) })}
                </span>
              )}
            </h3>
            <input
              type="search"
              value={filter}
              autoFocus
              placeholder={t('gatewayModelFilter')}
              aria-label={t('gatewayModelFilter')}
              onChange={(event) => setFilter(event.target.value)}
            />
            {listed.length ? (
              <ul className="model-roster">
                {listed.map((model) => (
                  <ModelRow
                    key={model}
                    t={t}
                    report={report}
                    model={model}
                    instance={instance}
                    roster={roster && { ...roster, modelDetails: health.ModelDetails }}
                    reported={health?.ModelCapabilities}
                  />
                ))}
              </ul>
            ) : (
              <Vacant
                icon={models.length ? 'search' : 'chip'}
                label={models.length ? t('gatewayModelsMatchNone', { Text: filter.trim() }) : t('gatewayModelsNone')}
              />
            )}
            <div className="actions">
              <button type="button" onClick={() => setPicking(false)}>
                {t('dismiss')}
              </button>
            </div>
          </>
        )}
      </dialog>
    </section>
  );
}

/** A model the instance serves under a name of its own: what it can do, its settings, and disconnecting it. */
function BoundRow({
  priced,
  api,
  t,
  report,
  item,
  roster,
  routes,
  discovered,
}: Props & { priced: boolean | undefined; discovered: string[]; item: Bound; roster: Roster; routes: Routing }) {
  const tensor = contractOf(item);
  const tried = trialOf(item);
  const [trial, setTrial] = useState(false);
  const [changing, setChanging] = useState(false),
    [editing, setEditing] = useState(false),
    [busy, setBusy] = useState(false);
  async function disconnect() {
    if (
      !roster.disconnect ||
      !(await confirmAction(
        t('gatewayDisconnectConfirm', { Name: item.Id, Model: item.model }),
        t('gatewayDisconnectModel'),
      ))
    )
      return;
    setBusy(true);
    let removed: Data | undefined;
    try {
      removed = await routes.remove(item);
      await roster.disconnect(item);
      removed = undefined;
      toast(t('gatewayModelDisconnected', { Name: item.Id }));
    } catch (error) {
      const refused = inUseMessage(t, error, item.Id);
      if (refused) toast(refused, 'bad');
      else report(error);
      // The binding stays, so its route is published again.
      if (removed) await routes.restore(removed).catch(report);
    } finally {
      setBusy(false);
    }
  }
  return (
    <li>
      <span className="bound-name">
        <strong>{item.Id}</strong>
        {item.kind === 'Bindings' && priced !== undefined && (
          <small className={priced ? 'priced' : 'unpriced'}>{t(priced ? 'billingReady' : 'billingMissing')}</small>
        )}
        {item.model !== item.Id && <code>{item.model}</code>}
      </span>
      <span className="model-tags">
        {item.tags.map((tag) => (
          <span key={tag}>{tagName(t, tag)}</span>
        ))}
      </span>
      <div className="BoundActions">
        {(tensor || tried) &&
          api.holds('Sessions:Read') &&
          api.holds('Sessions:Write') &&
          api.holds('Configuration:Write') &&
          api.holds('Gateway:Read') && (
            <button type="button" className="quiet" disabled={busy} onClick={() => setTrial(true)}>
              {t(tensor ? 'tensorTrial' : tried === 'Decisions' ? 'decisionTrial' : 'musicTrial')}
            </button>
          )}
        {item.kind === 'Bindings' &&
          api.holds('Configuration:Write') &&
          api.holds('Gateway:Read') &&
          api.holds('Configuration:Read') && (
            <button type="button" className="quiet" disabled={busy} onClick={() => setChanging(true)}>
              {t('gatewayChangeModel')}
            </button>
          )}
        <button
          type="button"
          className="icon-button"
          aria-label={t('gatewayBindingSettings', { Name: item.Id })}
          title={t('gatewayBindingSettings', { Name: item.Id })}
          onClick={() => setEditing(true)}
        >
          <Icon name="tune" />
        </button>
        {roster.disconnect && (
          <button
            type="button"
            className="icon-button"
            aria-label={t('gatewayDisconnectModel')}
            title={t('gatewayDisconnectModel')}
            disabled={busy}
            onClick={() => void disconnect()}
          >
            <Icon name="trash" />
          </button>
        )}
      </div>
      {tensor && <TensorFields contract={tensor} t={t} />}
      {trial && tensor && <TensorTrial t={t} api={api} item={item} contract={tensor} close={() => setTrial(false)} />}
      {trial && tried === 'Decisions' && <DecisionTrial t={t} api={api} item={item} close={() => setTrial(false)} />}
      {trial && tried === 'Music' && <MusicTrial t={t} api={api} item={item} close={() => setTrial(false)} />}
      {changing && (
        <ModelChange
          api={api}
          item={item}
          roster={roster}
          discovered={discovered}
          t={t}
          report={report}
          close={() => setChanging(false)}
        />
      )}
      {editing && (
        <FormDialog wide label={t('gatewayBindingSettings', { Name: item.Id })} close={() => setEditing(false)}>
          <GatewayForm
            key={`${item.Id}:${item.Revision}`}
            api={api}
            t={t}
            report={report}
            kind={item.kind as never}
            value={item.body}
            expected={item.Revision}
            catalog={roster.catalog}
            omit={['Instance']}
            cancel={() => setEditing(false)}
            submit={{
              type: item.kind === 'Bindings' ? 'ModelBinding' : 'CapabilityBinding',
              publish: async (next) => {
                await roster.update(item.kind, next, item.Revision);
                return next;
              },
            }}
            saved={() => setEditing(false)}
          />
        </FormDialog>
      )}
    </li>
  );
}

/** One listed model: the bindings that use it, or connecting it under a name with tags. */
function ModelRow({
  t,
  report,
  model,
  instance,
  roster,
  reported,
}: {
  t: Translate;
  report: (error: unknown) => void;
  model: string;
  instance: { Id: string; Revision: number };
  roster?: Roster | undefined;
  /** The provider tools and media the instance's last probe reported, by model. */
  reported?: unknown;
}) {
  const contract = roster?.modelDetails?.[model]?.Contract;
  const tensor = roster?.modelDetails?.[model]?.Tensor;
  const own = reported && typeof reported === 'object' ? (reported as Record<string, unknown>)[model] : undefined;
  const [open, setOpen] = useState<{ name: string; tags: string[] } | null>(null),
    [busy, setBusy] = useState(false);
  const bound = roster?.bound.filter((item) => item.model === model) ?? [];
  const driver = roster?.driver;
  const named = open?.name.trim() ?? '';
  async function refreshContract(item: Bound) {
    if (!roster || !contract || busy) return;
    const message = t('remoteRefreshConfirm', {
      Name: item.Id,
      Revision: String(contract.Revision),
      Context: String(contract.ContextTokens),
      Output: String(contract.MaxOutputTokens),
    });
    if (!(await confirmAction(message, t('remoteRefresh')))) return;
    setBusy(true);
    try {
      const made = bindingFor(roster, instance, model, item.Id, contract.Capabilities);
      if ('body' in made)
        await roster.update('Bindings', { ...item.body, ...made.body, Revision: item.Revision + 1 }, item.Revision);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  async function connect() {
    if (!roster || !open) return;
    const made = bindingFor(roster, instance, model, named, open.tags);
    if ('missing' in made) {
      report(new Failure('Config.Missing', t('gatewayCapabilityMissing', { Capability: made.missing }), true));
      return;
    }
    setBusy(true);
    try {
      await roster.publish(made.kind, made.body);
      setOpen(null);
      toast(
        t(made.kind === 'Bindings' && open.tags.includes('Chat') ? 'gatewayModelUnrouted' : 'gatewayModelConnected', {
          Model: model,
          Name: named,
        }),
      );
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <li className={open ? 'open' : undefined}>
      <div className="model-row">
        <code>{model}</code>
        {bound.map((item) => (
          <span key={item.Id} className="model-bound">
            <span className="model-binding">{item.Id}</span>
            {contract && !equal(item.body.Parameters, { Contract: contract }) && (
              <button type="button" className="quiet" disabled={busy} onClick={() => void refreshContract(item)}>
                {t('remoteRefresh')}
              </button>
            )}
            {item.tags.map((tag) => (
              <span key={tag} className="model-tag">
                {tagName(t, tag)}
              </span>
            ))}
          </span>
        ))}
        {driver && !open && !suggestedTags(roster, model, own).length && (
          <span className="muted model-unserved">{t('gatewayModelNoDriver')}</span>
        )}
        {driver && !open && suggestedTags(roster, model, own).length > 0 && (
          <button
            type="button"
            className="quiet model-connect"
            onClick={() => {
              const tags = suggestedTags(roster, model, own);
              setOpen({ name: suggestedName(model, roster.names), tags });
            }}
          >
            {t('gatewayConnectModel')}
          </button>
        )}
      </div>
      {open && driver && (
        <form
          className="model-connection"
          onSubmit={(event) => {
            event.preventDefault();
            void connect();
          }}
        >
          <label>
            {t('gatewayBindingName')}
            <input
              value={open.name}
              maxLength={128}
              onChange={(event) => setOpen({ ...open, name: event.target.value })}
              aria-invalid={roster.names.has(named) || undefined}
            />
          </label>
          {tensor && <TensorFields t={t} contract={tensor} />}
          {contract && (
            <div className="remote-contract">
              <span>
                {t('remoteContract', {
                  Revision: String(contract.Revision),
                  Context: String(contract.ContextTokens),
                  Output: String(contract.MaxOutputTokens),
                })}
              </span>
              {contract.Terms?.map((term) => (
                <div key={term.Candidate + '-' + term.Model}>
                  <strong>{term.Model}</strong> · {term.Plan?.Book?.Provider}{' '}
                  {term.Plan?.BillingCurrency ?? term.Plan?.Book?.Currencies.join(' / ')}
                  {term.Prices.map((price) => (
                    <div key={price.Id}>
                      {price.Metric} · {price.PricePerUnit} {price.Currency} / {price.Unit}
                    </div>
                  ))}
                  {!term.Prices.length && !term.Plan?.Book && t('remoteUnpriced')}
                </div>
              ))}
            </div>
          )}
          <div className="model-tags" role="group" aria-label={t('gatewayModelTags')}>
            {(roster.modelDetails ? suggestedTags(roster, model) : rosterTags(roster)).map((tag) => (
              <button
                key={tag}
                type="button"
                disabled={!!contract}
                aria-pressed={open.tags.includes(tag)}
                onClick={() => {
                  const tags = toggledTags(roster, open.tags, tag);
                  setOpen({ ...open, tags });
                }}
              >
                {tagName(t, tag)}
              </button>
            ))}
          </div>
          <div className="actions">
            <button type="button" className="quiet" onClick={() => setOpen(null)}>
              {t('apiKeyCancel')}
            </button>
            <button className="primary" disabled={busy || !named || roster.names.has(named) || !open.tags.length}>
              {t('gatewayConnectModel')}
            </button>
          </div>
        </form>
      )}
    </li>
  );
}

/** The policies, quotas and consumers of the gateway. */
function Access({ api, t, report, changed }: Props & { changed: () => Promise<void> }) {
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [lists, setLists] = useState<Partial<Record<Kind, Data[]>>>({});
  const [open, setOpen] = useState<{ kind: Kind; value: Data; expected: number } | null>(null);
  async function load() {
    const read = await Promise.all(accessKinds.map(async (kind) => [kind, await listAll(api, kind)] as const));
    const lists: Partial<Record<Kind, Data[]>> = {};
    for (const [kind, items] of read) lists[kind] = items.sort((a, b) => naturalOrder(String(a.Id), String(b.Id)));
    setLists(lists);
    return lists;
  }
  const show = (kind: Kind, value: Data) => setOpen({ kind, value, expected: Number(value.Revision) });
  useEffect(() => {
    gatewayCatalog(api).then(setCatalog).catch(report);
    load().then((lists) => {
      const kind = accessKinds.find((kind) => lists[kind]?.length);
      if (kind) show(kind, lists[kind]![0]!);
    }, report);
  }, [api]);
  return (
    <div className="configuration gateway-config">
      <Sidebar
        t={t}
        rows={accessKinds.map((kind) => ({
          key: kind,
          label: t(labels[kind] ?? 'configuration'),
          add: {
            label: t('configNewKind', { Kind: t(labels[kind] ?? 'configuration') }),
            select: () => setOpen({ kind, value: initialConfiguration(kind) as Data, expected: 0 }),
          },
          items: (lists[kind] ?? []).map((item) => ({
            key: `${kind}:${String(item.Id)}`,
            label: String(item.Id),
            current: open?.kind === kind && !!open.expected && open.value.Id === item.Id,
            select: () => show(kind, item),
          })),
        }))}
      />
      <section className="config-editor">
        {open && catalog && (
          <GatewayForm
            key={`${open.kind}:${String(open.value.Id)}:${open.expected}`}
            api={api}
            t={t}
            report={report}
            kind={open.kind}
            value={open.value}
            expected={open.expected}
            catalog={catalog}
            heading={
              <div className="editor-title">
                <h2>{open.expected ? String(open.value.Id) : t('configNew')}</h2>
                <span className="tag">{t(labels[open.kind] ?? 'configuration')}</span>
              </div>
            }
            saved={(value) => {
              void changed();
              load().then((lists) => {
                const item = lists[open.kind]?.find((item) => item.Id === value.Id);
                if (item) show(open.kind, item);
              }, report);
            }}
          />
        )}
      </section>
    </div>
  );
}

export function Gateway({
  api,
  t,
  report,
  changed,
  backends,
}: Props & { changed: () => Promise<void>; /** The backend instance editor. */ backends: ReactNode }) {
  const [view, setView] = useState<'gatewayBackends' | 'gatewayAccess' | 'gatewayPriceBook' | 'gatewayUsage'>(
    'gatewayBackends',
  );
  return (
    <main className="gateway">
      <div className="gateway-head">
        <h1>{t('gatewayTitle')}</h1>
        <Segments
          label={t('gatewayTitle')}
          items={(['gatewayBackends', 'gatewayAccess', 'gatewayPriceBook', 'gatewayUsage'] as const).map(
            (item) => [item, t(item)] as const,
          )}
          value={view}
          choose={setView}
        />
      </div>
      <div hidden={view !== 'gatewayBackends'}>{backends}</div>
      {view === 'gatewayAccess' && <Access api={api} t={t} report={report} changed={changed} />}
      {view === 'gatewayPriceBook' && <PriceBook api={api} t={t} report={report} />}
      {view === 'gatewayUsage' && <Usage api={api} t={t} report={report} />}
    </main>
  );
}
