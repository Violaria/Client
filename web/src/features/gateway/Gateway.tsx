import { Sidebar } from '../../app/Sidebar.tsx';
import { latestItems } from '../configuration/versions.ts';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import type { GatewayInstanceStatus, GatewayHealthView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { parse, object, withoutRevision, type Data } from '../configuration/editor.ts';
import { Usage } from './Usage.tsx';
import { timestamp } from './usage.ts';
import { kinds, list, send, initialConfiguration, testFault, testInstance } from './client.ts';
import type { Kind, Configuration, Page } from './client.ts';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { gatewayCatalog, routing, type Routing } from './routing.ts';
import { GatewayForm } from './GatewayForm.tsx';
import type { Catalog } from '../configuration/schema.ts';
import {
  bindingFor,
  driversFor,
  naturalOrder,
  proposedDriver,
  rosterTags,
  suggestedName,
  suggestedTags,
  tagName,
  toggledTags,
  type Bound,
  type Roster,
} from '../configuration/roster.ts';
import { inUseMessage } from '../configuration/deletion.ts';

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
const identity = (item: Configuration) => `${item.Value.Id}@${item.Value.Revision}`;
/** The highest listed revision of an ID. */
function latestOf(items: Configuration[], id: string): Configuration | undefined {
  let latest: Configuration | undefined;
  for (const item of items)
    if (item.Value.Id === id && item.Value.Revision > (latest?.Value.Revision ?? 0)) latest = item;
  return latest;
}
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
  observed,
}: {
  instance: { Id: string; Revision: number };
  roster?: Roster | undefined;
  /** Indicator tiles the page shows before the connection, such as the driver and the API key. */
  tiles?: ReactNode;
  /** Takes what a test found. */
  observed?: (result: unknown) => void;
} & Props) {
  const [status, setStatus] = useState<GatewayInstanceStatus | null>(null),
    [health, setHealth] = useState<GatewayHealthView | null>(null),
    [busy, setBusy] = useState(false),
    [fault, setFault] = useState(''),
    [picking, setPicking] = useState(false),
    [filter, setFilter] = useState('');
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
  // Reasons the Host cannot use the instance, from its own configuration.
  const problems = status
    ? [
        !status.Implemented && t('gatewayDriverMissing'),
        !status.Enabled && t('gatewayInstanceDisabled'),
        status.Credential && !status.Credential.Ready && t('gatewayKeyMissing'),
        status.Implemented && status.Enabled && !status.Ready && !(status.Credential && !status.Credential.Ready)
          ? t('gatewayConfigInvalid')
          : false,
      ].filter((text): text is string => !!text)
    : [];
  const tested = health?.LastProbeOk;
  const state = problems.length ? 'blocked' : tested === undefined ? 'untested' : tested ? 'reachable' : 'unreachable';
  const now = health?.ObservedAtUnixMs ?? 0;
  const models = health?.Models;
  const connected = [...new Set(roster?.bound.map((item) => item.model) ?? [])].sort(naturalOrder);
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
                {t(
                  state === 'blocked'
                    ? 'gatewayConnectionBlocked'
                    : state === 'untested'
                      ? 'gatewayConnectionUntested'
                      : state === 'reachable'
                        ? 'gatewayConnectionOk'
                        : 'gatewayConnectionFailed',
                )}
              </span>
            )}
            <button className="quiet" disabled={busy || !!problems.length} onClick={() => void load(true)}>
              {busy ? t('gatewayTesting') : t('gatewayTestConnection')}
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
      {status && health && (
        <div className="gateway-connection">
          {problems.map((text) => (
            <p key={text}>{text}</p>
          ))}
          {roster && (
            <div className="gateway-models">
              <h4>
                {t('gatewayConnectedModels', { Count: roster.bound.length })}
                <button
                  type="button"
                  className="quiet model-choose"
                  disabled={!models?.length}
                  onClick={() => {
                    setFilter('');
                    setPicking(true);
                  }}
                >
                  {t('gatewayChooseModels')}
                </button>
              </h4>
              {connected.length ? (
                <ul className="model-roster">
                  {connected.map((model) => (
                    <ModelRow
                      key={model}
                      api={api}
                      t={t}
                      report={report}
                      model={model}
                      instance={instance}
                      roster={roster && { ...roster, modelDetails: health.ModelDetails }}
                      routes={routes}
                      reported={health?.ModelCapabilities}
                      connectable={false}
                    />
                  ))}
                </ul>
              ) : (
                <p className="muted">{t('gatewayConnectedNone')}</p>
              )}
            </div>
          )}
          {health.Successful + health.Failed > 0 && (
            <p>{t('gatewayRecentCalls', { Succeeded: String(health.Successful), Failed: String(health.Failed) })}</p>
          )}
          {health.CooldownUntilUnixMs !== undefined && health.CooldownUntilUnixMs > now && (
            <p>{t('gatewayCooldownUntil', { Time: timestamp(health.CooldownUntilUnixMs, t) })}</p>
          )}
          {health.CircuitEnabled && health.Circuit !== 'Closed' && <p>{t('gatewayCircuitOpenNote')}</p>}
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
                    api={api}
                    t={t}
                    report={report}
                    model={model}
                    instance={instance}
                    roster={roster && { ...roster, modelDetails: health.ModelDetails }}
                    routes={routes}
                    reported={health?.ModelCapabilities}
                    connectable
                  />
                ))}
              </ul>
            ) : (
              <p className="muted">
                {models.length ? t('gatewayModelsMatchNone', { Text: filter.trim() }) : t('gatewayModelsNone')}
              </p>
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

/** One listed model: the bindings that use it, or connecting it under a name with tags. */
function ModelRow({
  api,
  t,
  report,
  model,
  instance,
  roster,
  routes,
  reported,
  connectable,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  model: string;
  instance: { Id: string; Revision: number };
  roster?: Roster | undefined;
  routes: Routing;
  /** The provider tools and media the instance's last probe reported, by model. */
  reported?: unknown;
  connectable: boolean;
}) {
  const own = reported && typeof reported === 'object' ? (reported as Record<string, unknown>)[model] : undefined;
  const [open, setOpen] = useState<{ name: string; tags: string[]; driver: string } | null>(null),
    [editing, setEditing] = useState<string | null>(null),
    [busy, setBusy] = useState(false);
  const bound = roster?.bound.filter((item) => item.model === model) ?? [];
  const driver = roster?.driver;
  const named = open?.name.trim() ?? '';
  async function connect() {
    if (!roster || !open) return;
    const chosen = roster.family.find((item) => item.Id === open.driver);
    const made = bindingFor(roster, instance, model, named, open.tags, chosen);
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
  async function disconnect(item: Bound) {
    if (!roster?.disconnect || !confirm(t('gatewayDisconnectConfirm', { Name: item.Id, Model: model }))) return;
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
    <li className={open ? 'open' : undefined}>
      <div className="model-row">
        <code>{model}</code>
        {bound.map((item) => (
          <span key={item.Id} className="model-bound">
            {roster && !connectable ? (
              <button
                type="button"
                className="quiet model-binding"
                aria-expanded={editing === item.Id}
                onClick={() => setEditing(editing === item.Id ? null : item.Id)}
              >
                {item.Id}
              </button>
            ) : (
              <span className="model-binding">{item.Id}</span>
            )}
            {item.tags.map((tag) => (
              <span key={tag} className="model-tag">
                {tagName(t, tag)}
              </span>
            ))}
            {item.driver && <span className="model-tag model-driver">{item.driver}</span>}
            {roster?.disconnect && (
              <button
                type="button"
                className="quiet model-disconnect"
                disabled={busy}
                onClick={() => void disconnect(item)}
              >
                {t('gatewayDisconnectModel')}
              </button>
            )}
          </span>
        ))}
        {driver && connectable && !open && !suggestedTags(roster, model, own).length && (
          <span className="muted model-unserved">{t('gatewayModelNoDriver')}</span>
        )}
        {driver && connectable && !open && suggestedTags(roster, model, own).length > 0 && (
          <button
            type="button"
            className="quiet model-connect"
            onClick={() => {
              const tags = suggestedTags(roster, model, own);
              setOpen({
                name: suggestedName(model, roster.names),
                tags,
                driver: proposedDriver(roster, tags)?.Id ?? driver.Id,
              });
            }}
          >
            {t('gatewayConnectModel')}
          </button>
        )}
      </div>
      {roster &&
        bound
          .filter((item) => item.Id === editing)
          .map((item) => (
            <GatewayForm
              key={`${item.Id}:${item.Revision}`}
              api={api}
              t={t}
              report={report}
              kind={item.kind as never}
              value={item.body}
              expected={item.Revision}
              catalog={roster.catalog}
              heading={<h4>{t('gatewayBindingSettings', { Name: item.Id })}</h4>}
              omit={['Instance']}
              submit={{
                type: item.kind === 'Bindings' ? 'ModelBinding' : 'CapabilityBinding',
                publish: async (next) => {
                  await roster.update(item.kind, next, item.Revision);
                  return next;
                },
              }}
              saved={() => setEditing(null)}
            />
          ))}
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
          <div className="model-tags" role="group" aria-label={t('gatewayModelTags')}>
            {(roster.modelDetails ? suggestedTags(roster, model) : rosterTags(roster)).map((tag) => (
              <button
                key={tag}
                type="button"
                aria-pressed={open.tags.includes(tag)}
                onClick={() => {
                  const tags = toggledTags(roster, open.tags, tag);
                  setOpen({ ...open, tags, driver: proposedDriver(roster, tags)?.Id ?? open.driver });
                }}
              >
                {tagName(t, tag)}
              </button>
            ))}
          </div>
          {driversFor(roster, open.tags).length > 0 && (
            <label>
              {t('fieldDriver')}
              <Select value={open.driver} onChange={(event) => setOpen({ ...open, driver: event.target.value })}>
                {driversFor(roster, open.tags).map((item) => (
                  <option key={item.Id} value={item.Id}>
                    {item.Id}
                  </option>
                ))}
              </Select>
            </label>
          )}
          <div className="actions">
            <button type="button" className="quiet" onClick={() => setOpen(null)}>
              {t('apiKeyCancel')}
            </button>
            <button
              className="primary"
              disabled={
                busy ||
                !named ||
                roster.names.has(named) ||
                !open.tags.length ||
                !driversFor(roster, open.tags).some((item) => item.Id === open.driver)
              }
            >
              {t('gatewayConnectModel')}
            </button>
          </div>
        </form>
      )}
    </li>
  );
}

interface Navigation {
  selected: Configuration | null;
  kind: Kind;
  page: Page | null;
  busy: boolean;
  pending: boolean;
  choose: (kind: Kind) => void;
  create: () => void;
  load: (after?: string) => void;
  select: (item: Configuration) => void;
}

/** The kind selector and the configurations of the selected kind, by name. */
function KindNavigation({ t, navigation }: { t: Translate; navigation: Navigation }) {
  const { kind, page, busy, pending, choose, create, load, select } = navigation;
  return (
    <Sidebar
      t={t}
      disabled={busy || pending}
      picker={
        <Select
          aria-label={t('kind')}
          value={kind}
          disabled={busy || pending}
          onChange={(event) => choose(event.target.value as Kind)}
        >
          {accessKinds.map((option) => (
            <option key={option} value={option}>
              {t(labels[option] ?? 'configuration')}
            </option>
          ))}
        </Select>
      }
      add={{ label: t('configNewKind', { Kind: t(labels[kind] ?? 'configuration') }), select: create }}
      rows={latestItems(
        (page?.Items ?? []).map((item) => ({
          key: identity(item),
          id: item.Value.Id,
          revision: item.Value.Revision,
          current: navigation.selected?.Value.Id === item.Value.Id,
          select: () => select(latestOf(page?.Items ?? [], item.Value.Id) ?? item),
        })),
      )}
    >
      {page?.Items.length === 0 && <p className="muted">{t('listEmpty')}</p>}
      {page?.NextId && (
        <button disabled={busy} onClick={() => load(page.NextId)}>
          {t('gatewayNext')}
        </button>
      )}
    </Sidebar>
  );
}

/** The ID a draft saves under, read from its text, or null while the text does not name one. */
function draftId(text: string): string | null {
  try {
    const body = parse(text);
    return object(body) && typeof body.Id === 'string' && body.Id ? body.Id : null;
  } catch {
    return null;
  }
}

/** The text a saved configuration opens with: everything but its revision. */
const opening = (value: unknown) => withoutRevision(JSON.stringify(value, null, 2));

export function Gateway({
  api,
  t,
  report,
  changed,
  backends,
}: Props & { changed: () => Promise<void>; /** The backend instance editor. */ backends: ReactNode }) {
  const [view, setView] = useState<'gatewayBackends' | 'gatewayAccess' | 'gatewayUsage'>('gatewayBackends');
  const selectFirst = useRef(true);
  const [kind, setKind] = useState<Kind>(accessKinds[0]!);
  const [page, setPage] = useState<Page | null>(null);
  const [selected, setSelected] = useState<Configuration | null>(null);
  // The text the draft opened with; saving waits for a change to it.
  const [opened, setOpened] = useState('');
  // The revision the draft replaces, 0 for a new configuration, and the operation the next save uses.
  const [expected, setExpected] = useState(0);
  const busy = false;
  const pending = false;
  const epoch = useRef(0);
  // What the forms pick from, loaded when the policies open.
  const [forms, setForms] = useState<Catalog | null>(null);
  useEffect(() => {
    if (view === 'gatewayAccess') gatewayCatalog(api).then(setForms).catch(report);
  }, [api, view]);
  async function load(kind: Kind, after?: string): Promise<Page | null> {
    epoch.current++;
    const request = epoch.current;
    try {
      const result = await send<Page>(api, list(kind, after));
      if (request === epoch.current) {
        setPage(result);
        const first = result.Items[0] && latestOf(result.Items, result.Items[0].Value.Id);
        if (selectFirst.current && first) select(first);
        return result;
      }
    } catch (error) {
      if (request === epoch.current) {
        report(error);
      }
    }
    return null;
  }
  useEffect(() => {
    void load(kind);
    return () => {
      epoch.current++;
    };
  }, [api, kind]);
  function open(value: string, base: number) {
    setOpened(value);
    setExpected(base);
  }
  function select(item: Configuration) {
    selectFirst.current = false;
    setSelected(item);
    open(opening(item.Value), item.Value.Revision);
  }
  const navigation: Navigation = {
    selected,
    kind,
    page,
    busy,
    pending,
    choose: (next) => {
      selectFirst.current = true;
      setKind(next);
      setSelected(null);
      setPage(null);
    },
    create: () => {
      selectFirst.current = false;
      setSelected(null);
      open(opening(initialConfiguration(kind)), 0);
    },
    load: (after) => void load(kind, after),
    select,
  };
  return (
    <main className="gateway">
      <h1>{t('gatewayTitle')}</h1>
      <div className="gateway-views" role="group" aria-label={t('gatewayTitle')}>
        {(['gatewayBackends', 'gatewayAccess', 'gatewayUsage'] as const).map((item) => (
          <button type="button" key={item} aria-pressed={view === item} onClick={() => setView(item)}>
            {t(item)}
          </button>
        ))}
      </div>
      <div hidden={view !== 'gatewayBackends'}>{backends}</div>
      <div hidden={view !== 'gatewayAccess'}>
        <div className="configuration gateway-config">
          <KindNavigation t={t} navigation={navigation} />
          <section className="config-editor">
            {opened && forms && (
              <GatewayForm
                api={api}
                t={t}
                report={report}
                kind={kind}
                value={parse(opened) as Data}
                expected={expected}
                catalog={forms}
                heading={<h3>{draftId(opened) ?? t(labels[kind] ?? 'configuration')}</h3>}
                saved={(value) => {
                  void changed();
                  void load(kind).then((result) => {
                    const latest = result && latestOf(result.Items, String(value.Id));
                    if (latest) select(latest);
                  });
                }}
              />
            )}
          </section>
        </div>
      </div>
      <section hidden={view !== 'gatewayUsage'}>
        <Usage api={api} t={t} report={report} showHeading={false} />
      </section>
    </main>
  );
}
