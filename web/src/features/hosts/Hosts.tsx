import { useEffect, useMemo, useRef, useState } from 'react';
import type { FormEvent, ReactNode } from 'react';
import { Icon } from '../../app/Menu.tsx';
import { CurrentProtocolVersion } from '@armillary/protocol';
import type { AttentionItem, GatewayInstanceStatus, HostHealth } from '@armillary/protocol';
import { pause, reconnectDelay, supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { errorText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { word } from '../gateway/usage.ts';
import { services } from '../configuration/services.ts';
import { instanceName } from '../configuration/instanceName.ts';
import type { ServiceIdentity } from '@armillary/protocol';
import { ATTENTION_PAGE_BYTES, markOutcomesSeen, readAttention } from '../workbench/attention.ts';
import { Activity } from '../workbench/Activity.tsx';
import { sessionActivity } from '../workbench/activity.ts';
import { needsPerson } from '../workbench/priority.ts';
import type { AttentionKind } from '@armillary/protocol';
import { instanceHealth, localAttention, loginOrigin, PEER_LIMIT, Peer, readHostHealth, sessionUrl } from './client.ts';
import type { AttentionSource } from './client.ts';
import { Vacant, Waiting } from '../../app/Placeholder.tsx';

type Report = (error: unknown) => void;
type Feed = {
  items: AttentionItem[];
  state: 'loading' | 'connected' | 'hostReconnecting' | 'hostReadStopped';
  error?: Failure;
};

function useFeed(source: AttentionSource, enabled: boolean): Feed {
  const [feed, setFeed] = useState<Feed>({ items: [], state: 'loading' });
  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    const { signal } = controller;
    let failures = 0;
    void (async () => {
      while (!signal.aborted) {
        try {
          if (source instanceof Peer) await source.identify(signal);
          const { items, cursor } = await readAttention(
            (target) => source.read(target, signal, ATTENTION_PAGE_BYTES),
            signal,
          );
          if (signal.aborted) return;
          setFeed({ items, state: 'loading' });
          await source.observe(
            cursor,
            signal,
            (event) => {
              setFeed((old) => {
                const rest = old.items.filter((item) => item.Id !== event.ItemId);
                return {
                  ...old,
                  items: event.Kind === 'Attention.Upserted' && event.Item ? [...rest, event.Item] : rest,
                };
              });
            },
            (connected) => {
              if (connected) failures = 0;
              setFeed((old) => ({ ...old, state: connected ? 'connected' : 'hostReconnecting' }));
            },
          );
        } catch (error) {
          if (signal.aborted) return;
          if (error instanceof Failure && /^(auth|protocol|request)\./.test(error.code)) {
            setFeed({ items: [], state: 'hostReadStopped', error });
            return;
          }
          // The response may have outlived the retained cursor, so read a new list.
          setFeed((old) => ({ ...old, state: 'hostReconnecting' }));
          await pause(reconnectDelay(++failures), signal);
        }
      }
    })();
    return () => controller.abort();
  }, [source, enabled]);
  return feed;
}

/** The address of `origin` without its scheme, as a Host is told apart. */
const address = (origin: string) => origin.replace(/^[a-z]+:\/\//, '');

/** A Host by its name and connection, with what its Sessions want; its address and ID under the name. */
function HostBand({
  report,
  source,
  origin,
  host,
  read,
  t,
  api,
  open,
  remove,
  facts,
  tools,
}: {
  report: Report;
  source: AttentionSource;
  origin: string;
  host: Pick<Api, 'hostId' | 'displayName'>;
  read: boolean;
  t: Translate;
  /** The Host of this page, which names its Sessions. */
  api?: Api;
  open?: (id: string) => void;
  remove?: () => void;
  /** More of what identifies the Host, after its address. */
  facts?: ReactNode;
  tools?: ReactNode;
}) {
  const feed = useFeed(source, read);
  const name = host.displayName ?? t('hostUnnamed');
  const items = feed.items;
  // What waits for the person is listed; outcomes stand as counts by kind, listed when their count is chosen.
  const waiting = items.filter((item) => needsPerson(item.Kind));
  const counts = new Map<AttentionKind, number>();
  for (const row of sessionActivity(items)) counts.set(row.Kind, (counts.get(row.Kind) ?? 0) + 1);
  const kinds = OUTCOME_KINDS.filter((kind) => counts.has(kind));
  const [listed, setListed] = useState<AttentionKind | null>(null);
  const shown = listed && counts.has(listed) ? listed : null;
  // Completions and failures of every Session are marked seen through the latest of each.
  const seeAll = api ? () => markOutcomesSeen(api, items, report) : undefined;
  const seeable = items.some((item) => item.Kind === 'Completed' || item.Kind === 'Failed');
  const state = read ? feed.state : 'hostReadUnavailable';
  const activity = (list: readonly AttentionItem[]) => (
    <Activity
      items={list}
      api={api}
      t={t}
      open={open && (({ Subject: subject }) => subject.SessionId && open(subject.SessionId))}
      href={open ? undefined : ({ Subject: subject }) => subject.SessionId && sessionUrl(origin, subject.SessionId)}
    />
  );
  return (
    <section className="host-band" aria-label={name}>
      <div className="host-band-head">
        <span className="host-band-icon" data-state={state}>
          <Icon name="server" />
        </span>
        <div className="host-band-name">
          <h2>{name}</h2>
          <span className="host-band-state" data-state={state}>
            {t(state)}
          </span>
          {state === 'connected' && waiting.length > 0 && (
            <span className="host-band-count" data-count={waiting.length}>
              {[...new Set(waiting.map((item) => item.Kind))]
                .map((kind) => `${t('attentionKind', { Kind: kind })} ${counts.get(kind) ?? 0}`)
                .join(' · ')}
            </span>
          )}
        </div>
        <p className="host-band-facts">
          <a href={origin} rel="noreferrer" title={t('hostOrigin')}>
            {address(origin)}
          </a>
          {facts}
          {host.hostId && <code title={`${t('hostIdentity')} ${host.hostId}`}>{host.hostId.slice(0, 8)}</code>}
        </p>
        <div className="host-band-tools">
          {tools}
          {remove && (
            <button
              type="button"
              className="icon-button"
              title={t('hostRemove')}
              aria-label={t('hostRemove')}
              onClick={remove}
            >
              <Icon name="close" />
            </button>
          )}
        </div>
      </div>
      {feed.error && <p role="alert">{errorText(t, feed.error, origin)}</p>}
      {waiting.length > 0 && activity(waiting)}
      {kinds.length > 0 && (
        <div className="host-outcomes">
          {kinds.map((kind) => (
            <button
              key={kind}
              type="button"
              className="host-outcome"
              data-kind={kind}
              aria-pressed={shown === kind}
              onClick={() => setListed(shown === kind ? null : kind)}
            >
              <span className="activity-mark" aria-hidden="true" />
              {t('attentionKind', { Kind: kind })}
              <b>{counts.get(kind)}</b>
            </button>
          ))}
          {seeAll && seeable && (
            <button type="button" className="host-outcomes-seen" onClick={seeAll}>
              {t('attentionSeenAll')}
            </button>
          )}
        </div>
      )}
      {shown && activity(items.filter((item) => item.Kind === shown))}
    </section>
  );
}

/** The kinds that report how a Run ended, in the order the overview counts them. */
const OUTCOME_KINDS: AttentionKind[] = ['Failed', 'Interrupted', 'Completed'];

/** At most this many pages of instance readings are read. */
const INSTANCE_PAGES = 20;
/** How an instance stands, as a colour. */
const HEALTH: Record<string, string> = { Healthy: 'good', Degraded: 'wait', Unavailable: 'bad' };

/** The Host's own readings and the health of its model instances, read while the page is in sight. */
function useHealth(api: Api, report: Report, visible: boolean) {
  const [host, setHost] = useState<HostHealth>();
  const [instances, setInstances] = useState<GatewayInstanceStatus[]>([]);
  // The instances that exist now; health is also kept for deleted ones, which the page leaves out.
  const [current, setCurrent] = useState<Map<string, ServiceIdentity & { kind: InstanceKind }>>();
  const [busy, setBusy] = useState(false);
  const gateway = api.holds('Gateway:Read') && supports(api, 'ModelGatewayManagement');
  const generation = useRef(0);
  async function load() {
    const current = ++generation.current;
    setBusy(true);
    const valid = () => generation.current === current;
    const tasks: Promise<void>[] = [
      readHostHealth(api).then((value) => {
        if (valid()) setHost(value);
      }),
    ];
    if (gateway) {
      tasks.push(
        services(api).then((directory) => {
          if (!valid()) return;
          const current = new Map<string, ServiceIdentity & { kind: InstanceKind }>();
          for (const [kind, group] of [
            ['chat', directory.LanguageModels],
            ['inference', directory.SpecializedInference],
            ['knowledge', directory.KnowledgeSources],
            ['mail', directory.MailAccounts],
          ] as const)
            for (const item of group.Items) current.set(item.Id, { ...item, kind });
          setCurrent(current);
        }),
      );
      tasks.push(
        (async () => {
          const all: GatewayInstanceStatus[] = [];
          let after: string | undefined;
          for (let pages = 0; pages < INSTANCE_PAGES; pages++) {
            const page = await instanceHealth(api, after);
            all.push(...page.items);
            after = page.nextId;
            if (!after) break;
          }
          if (valid()) setInstances(all);
        })(),
      );
    }
    const results = await Promise.allSettled(tasks);
    if (!valid()) return;
    for (const result of results) if (result.status === 'rejected') report(result.reason);
    setBusy(false);
  }
  useEffect(() => {
    if (!visible) return;
    void load();
    return () => {
      generation.current++;
    };
  }, [api, gateway, visible]);
  // One reading for each instance: that of its newest revision.
  const latest = new Map<string, GatewayInstanceStatus>();
  for (const status of instances) {
    const id = status.Instance.Id;
    if (!current?.has(id)) continue;
    const was = latest.get(id);
    if (!was || Number(status.Instance.Revision) > Number(was.Instance.Revision)) latest.set(id, status);
  }
  const shown = [...latest.values()]
    .map((status) => {
      const config = current?.get(status.Instance.Id);
      return {
        status,
        name: instanceName(config ?? { Id: status.Instance.Id }),
        kind: config?.kind,
      };
    })
    .toSorted(
      (a, b) => a.name.label.localeCompare(b.name.label) || (a.name.badge ?? '').localeCompare(b.name.badge ?? ''),
    );
  // A resource group of one instance is named after it in older configurations.
  const groupName = (name: string) => {
    const config = current?.get(name);
    return config ? instanceName(config).label : name;
  };
  return { host, shown, busy, gateway, load, groupName };
}

/** What an instance serves, from the capabilities of its driver. */
type InstanceKind = 'chat' | 'inference' | 'knowledge' | 'mail';
const KINDS = [
  ['chat', 'hostInstanceChat'],
  ['inference', 'hostInstanceInference'],
  ['knowledge', 'hostInstanceKnowledge'],
  ['mail', 'hostInstanceMail'],
] as const;
type Health = ReturnType<typeof useHealth>;

/** The Host's readings in one instrument window: each part of the Host, its instances and its resource groups. */
function Readings({ health: { host, shown, gateway, groupName }, t }: { health: Health; t: Translate }) {
  if (!host) return null;
  const healthy = shown.filter((item) => item.status.Health === 'Healthy').length;
  return (
    <dl className="health-indicators host-readings">
      {(
        [
          ['server', 'hostService', host.Alive],
          ['database', 'hostStorage', host.StorageReady],
          ['globe', 'hostWeb', host.WebAvailable],
        ] as const
      ).map(([icon, key, ready]) => (
        <div key={key}>
          <dt>
            <Icon name={icon} />
            {t(key)}
          </dt>
          <dd className={ready ? 'ready' : 'unavailable'}>{t(ready ? 'hostReady' : 'stateUnavailable')}</dd>
        </div>
      ))}
      {gateway && shown.length > 0 && (
        <div>
          <dt>
            <Icon name="parts" />
            {t('hostInstances')}
          </dt>
          <dd className="host-reading-count">
            <span title={t('gatewayHealthHealthy')}>
              <strong>{healthy}</strong> / {shown.length}
            </span>
            <span className="host-instance-strip" aria-hidden="true">
              {shown.map(({ status }) => (
                <i key={status.Instance.Id} data-tone={HEALTH[status.Health]} />
              ))}
            </span>
          </dd>
        </div>
      )}
      {host.ResourceGroups?.map((group) => (
        <div key={group.Name}>
          <dt title={t('hostResourceGroups')}>
            <Icon name="chip" />
            {groupName(group.Name)}
          </dt>
          <dd className="host-reading-count">
            <span title={`${t('hostAvailable')} / ${t('hostCapacity')}`}>
              <strong>{group.Available}</strong> / {group.Capacity}
            </span>
            {group.Capacity > 0 && <meter aria-hidden="true" min={0} max={group.Capacity} value={group.Available} />}
            {group.Queued > 0 && (
              <span className="host-reading-queue">
                {t('hostQueued')} {group.Queued}
              </span>
            )}
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** Each backend instance of the Host as a tile, grouped by what it serves: its name, its driver and how it stands. */
function Instances({ health: { shown, busy, gateway }, t }: { health: Health; t: Translate }) {
  if (!gateway) return null;
  return (
    <section className="host-instances">
      <h2>{t('hostInstances')}</h2>
      {busy && !shown.length && <Waiting t={t} />}
      {!busy && !shown.length && <Vacant icon="parts" label={t('hostNoInstances')} />}
      {KINDS.map(([kind, label]) => {
        const items = shown.filter((item) => item.kind === kind);
        return (
          items.length > 0 && (
            <div className="host-instance-kind" key={kind}>
              <h3>
                {t(label)} <span>{items.length}</span>
              </h3>
              <div className="host-instance-grid">
                {items.map(({ status, name }) => (
                  <div
                    key={status.Instance.Id}
                    className="host-instance"
                    data-tone={HEALTH[status.Health]}
                    title={`${name.label}${name.badge ? ` · ${name.badge}` : ''} · ${word(t, status.Health)}`}
                  >
                    <i aria-hidden="true" />
                    <span className="host-instance-name">{name.label}</span>
                    {name.badge && <span className="tag">{name.badge}</span>}
                    {status.Health !== 'Healthy' && (
                      <span className="host-instance-health">{word(t, status.Health)}</span>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )
        );
      })}
    </section>
  );
}

export function Hosts({
  api,
  t,
  report,
  open,
  visible,
}: {
  api: Api;
  t: Translate;
  report: Report;
  open: (id: string) => void;
  visible: boolean;
}) {
  const [origin, setOrigin] = useState('');
  const [peers, setPeers] = useState<Peer[]>([]);
  const [connecting, setConnecting] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const addressField = useRef<HTMLInputElement>(null);
  const keyField = useRef<HTMLInputElement>(null);
  const handshake = useRef<AbortController | null>(null);
  useEffect(() => () => handshake.current?.abort(), []);
  function resetConnection() {
    handshake.current?.abort();
    handshake.current = null;
    if (keyField.current) keyField.current.value = '';
    setConnecting(false);
    setFailure(null);
  }
  const source = useMemo(() => localAttention(api), [api]);
  async function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const key = new FormData(form).get('Key');
    form.reset();
    if (handshake.current || typeof key !== 'string' || peers.length >= PEER_LIMIT) return;
    const controller = new AbortController();
    handshake.current = controller;
    const { signal } = controller;
    setConnecting(true);
    setFailure(null);
    try {
      const address = loginOrigin(origin);
      if (address === location.origin || peers.some((peer) => peer.origin === address)) {
        throw new Failure('Request.Invalid', 'This origin is already in the dashboard');
      }
      const peer = new Peer(address, key);
      await peer.identify(signal);
      if (peer.hostId === api.hostId || peers.some((other) => other.hostId === peer.hostId)) {
        throw new Failure('Protocol.Identity', 'This Host is already in the dashboard');
      }
      if (signal.aborted) return;
      setPeers((old) => [...old, peer]);
      setOrigin('');
      dialog.current?.close();
    } catch (error) {
      if (!signal.aborted)
        setFailure(error instanceof Failure ? error : new Failure('Connection.Failed', 'Could not reach peer'));
    } finally {
      if (!signal.aborted) {
        handshake.current = null;
        setConnecting(false);
      }
    }
  }
  const health = useHealth(api, report, visible);
  return (
    <main className="hosts" hidden={!visible}>
      <HostBand
        report={report}
        source={source}
        origin={location.origin}
        host={api}
        api={api}
        t={t}
        read={visible && supports(api, 'AttentionView') && api.holds('Sessions:Read')}
        open={open}
        facts={
          <span title={t('hostProtocol')}>
            {t('hostProtocol')} {CurrentProtocolVersion}
          </span>
        }
        tools={
          <>
            <button
              type="button"
              className="icon-button"
              title={t('refresh')}
              aria-label={t('refresh')}
              disabled={health.busy}
              onClick={() => void health.load()}
            >
              <Icon name="refresh" />
            </button>
            <button
              type="button"
              className="host-add"
              aria-haspopup="dialog"
              disabled={peers.length >= PEER_LIMIT}
              onClick={() => {
                dialog.current?.showModal();
                addressField.current?.focus();
              }}
            >
              <Icon name="plus" />
              {t('hostAdd')}
            </button>
          </>
        }
      />
      <Readings health={health} t={t} />
      <Instances health={health} t={t} />
      {peers.map((peer) => (
        <HostBand
          report={report}
          key={peer.origin}
          source={peer}
          origin={peer.origin}
          host={peer}
          t={t}
          read
          remove={() => setPeers((old) => old.filter((item) => item !== peer))}
        />
      ))}
      <dialog className="host-add-dialog" ref={dialog} aria-label={t('hostAdd')} onClose={resetConnection}>
        <div className="section-head">
          <h2>{t('hostAdd')}</h2>
          <button type="button" aria-label={t('workbenchClosePane')} onClick={() => dialog.current?.close()}>
            ×
          </button>
        </div>
        <form className="host-connect" onSubmit={(event) => void add(event)}>
          <label>
            {t('hostOrigin')}
            <input
              type="url"
              ref={addressField}
              value={origin}
              onChange={(event) => setOrigin(event.target.value)}
              placeholder="https://…"
              required
            />
          </label>
          <label>
            {t('accessKey')}
            <input ref={keyField} type="password" name="key" autoComplete="off" required />
          </label>
          {failure && <p role="alert">{errorText(t, failure, origin)}</p>}
          <button className="primary" disabled={connecting || peers.length >= PEER_LIMIT}>
            {t(connecting ? 'loading' : 'connect')}
          </button>
        </form>
      </dialog>
    </main>
  );
}
