import { useEffect, useMemo, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { CurrentProtocolVersion } from '@armillary/protocol';
import type { AttentionItem, GatewayInstanceStatus, HostHealth } from '@armillary/protocol';
import { pause, reconnectDelay, supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { errorText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { word } from '../gateway/usage.ts';
import { newestConfigs } from '../gateway/routing.ts';
import { instanceName } from '../configuration/instanceName.ts';
import type { Data } from '../configuration/editor.ts';
import { ATTENTION_PAGE_BYTES, readAttention } from '../workbench/attention.ts';
import { Activity } from '../workbench/Activity.tsx';
import { sessionActivity } from '../workbench/activity.ts';
import { instanceHealth, localAttention, loginOrigin, PEER_LIMIT, Peer, readHostHealth, sessionUrl } from './client.ts';
import type { AttentionSource } from './client.ts';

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

function FeedView({
  source,
  origin,
  host,
  read,
  t,
  api,
  open,
  remove,
}: {
  source: AttentionSource;
  origin: string;
  host: Pick<Api, 'hostId' | 'displayName'>;
  read: boolean;
  t: Translate;
  /** The Host of this page, which names its Sessions. */
  api?: Api;
  open?: (id: string) => void;
  remove?: () => void;
}) {
  const feed = useFeed(source, read);
  const name = host.displayName ?? t('hostUnnamed');
  const items = feed.items;
  const sessions = sessionActivity(items).length;
  return (
    <section className="host-card" aria-label={name}>
      <details className="host-address">
        <summary>
          <span className="host-name">{name}</span>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <circle cx="10" cy="10" r="7.5" />
            <path d="M10 9v5m0-8v1" />
          </svg>
          <span className="sr-only">{t('hostIdentity')}</span>
        </summary>
        <dl>
          <dt>{t('hostOrigin')}</dt>
          <dd>
            <a href={origin} rel="noreferrer">
              {origin}
            </a>
          </dd>
          <dt>{t('hostIdentity')}</dt>
          <dd>
            <code>{host.hostId}</code>
          </dd>
        </dl>
        {remove && (
          <button type="button" onClick={remove}>
            {t('hostRemove')}
          </button>
        )}
      </details>
      <div className="host-reading" role="status">
        <span data-state={read ? feed.state : 'hostReadUnavailable'}>
          {read ? t(feed.state) : t('hostReadUnavailable')}
        </span>
        {read && feed.state === 'connected' && (
          <span>{t('hostActivityCount', { Count: sessions, CountText: String(sessions) })}</span>
        )}
      </div>
      {feed.error && <p role="alert">{errorText(t, feed.error, origin)}</p>}
      {items.length > 0 && (
        <Activity
          items={items}
          api={api}
          t={t}
          open={open && (({ Subject: subject }) => subject.SessionId && open(subject.SessionId))}
          href={open ? undefined : ({ Subject: subject }) => subject.SessionId && sessionUrl(origin, subject.SessionId)}
        />
      )}
    </section>
  );
}

function HealthView({ api, t, report }: { api: Api; t: Translate; report: Report }) {
  const [host, setHost] = useState<HostHealth>();
  const [instances, setInstances] = useState<GatewayInstanceStatus[]>([]);
  // The instances that exist now; health is also kept for deleted ones, which the table leaves out.
  const [current, setCurrent] = useState<Map<string, Data>>();
  const [next, setNext] = useState<string>();
  const [busy, setBusy] = useState(false);
  const gateway = api.holds('Gateway:Read') && supports(api, 'ModelGatewayManagement');
  const generation = useRef(0);
  async function load(after?: string) {
    const current = ++generation.current;
    setBusy(true);
    const valid = () => generation.current === current;
    const tasks: Promise<void>[] = [];
    if (!after)
      tasks.push(
        readHostHealth(api).then((value) => {
          if (valid()) setHost(value);
        }),
      );
    if (gateway && !after)
      tasks.push(
        newestConfigs(api, 'Instances').then((items) => {
          if (valid()) setCurrent(new Map(items.map((item) => [String(item.Id), item])));
        }),
      );
    if (gateway)
      tasks.push(
        instanceHealth(api, after).then((page) => {
          if (!valid()) return;
          setInstances((old) => (after ? [...old, ...page.items] : page.items));
          setNext(page.nextId);
        }),
      );
    const results = await Promise.allSettled(tasks);
    if (!valid()) return;
    for (const result of results) if (result.status === 'rejected') report(result.reason);
    setBusy(false);
  }
  useEffect(() => {
    void load();
    return () => {
      generation.current++;
    };
  }, [api, gateway]);
  const status = (ok: boolean) => t(ok ? 'hostReady' : 'stateUnavailable');
  const shown = (current ? instances.filter((item) => current.has(item.Instance.Id)) : instances).toSorted((a, b) => {
    const x = instanceName(current?.get(a.Instance.Id) ?? { Id: a.Instance.Id });
    const y = instanceName(current?.get(b.Instance.Id) ?? { Id: b.Instance.Id });
    return x.label.localeCompare(y.label) || (x.badge ?? '').localeCompare(y.badge ?? '');
  });
  return (
    <section className="host-health">
      <div className="section-head">
        <h2>{t('hostHealth')}</h2>
        <button disabled={busy} onClick={() => void load()}>
          {t('refresh')}
        </button>
      </div>
      {host && (
        <dl className="health-indicators">
          {(
            [
              ['hostService', host.Alive],
              ['hostStorage', host.StorageReady],
              ['hostWeb', host.WebAvailable],
            ] as const
          ).map(([key, ready]) => (
            <div key={key}>
              <dt>{t(key)}</dt>
              <dd className={ready ? 'ready' : 'unavailable'}>{status(ready)}</dd>
            </div>
          ))}
          <div>
            <dt>{t('hostModels')}</dt>
            <dd>{t('hostNotProbed')}</dd>
          </div>
        </dl>
      )}
      <details className="host-metadata">
        <summary>{t('hostIdentity')}</summary>
        <dl>
          <dt>{t('server')}</dt>
          <dd>{location.origin}</dd>
          <dt>{t('hostIdentity')}</dt>
          <dd>
            <code>{api.hostId}</code>
          </dd>
          <dt>{t('hostProtocol')}</dt>
          <dd>
            <code>{CurrentProtocolVersion}</code>
          </dd>
        </dl>
      </details>
      {host?.ResourceGroups && (
        <>
          <h3>{t('hostResourceGroups')}</h3>
          {host.ResourceGroups.length ? (
            <table>
              <thead>
                <tr>
                  <th>{t('hostResourceGroups')}</th>
                  <th>{t('hostCapacity')}</th>
                  <th>{t('hostAvailable')}</th>
                  <th>{t('hostQueued')}</th>
                </tr>
              </thead>
              <tbody>
                {host.ResourceGroups.map((group) => (
                  <tr key={group.Name}>
                    <th scope="row">{group.Name}</th>
                    <td>{group.Capacity}</td>
                    <td className="resource-reading">
                      <span>{group.Available}</span>
                      {group.Capacity > 0 && (
                        <meter aria-hidden="true" min={0} max={group.Capacity} value={group.Available} />
                      )}
                    </td>
                    <td>{group.Queued}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <p>{t('hostNoResources')}</p>
          )}
        </>
      )}
      {gateway && (
        <>
          <h3>{t('hostInstances')}</h3>
          {busy && !instances.length && <p className="late">{t('loading')}</p>}
          {!busy && !shown.length && <p className="late">{t('hostNoInstances')}</p>}
          {shown.length > 0 && (
            <table>
              <thead>
                <tr>
                  <th>{t('hostInstances')}</th>
                  <th>{t('gatewayStatus')}</th>
                </tr>
              </thead>
              <tbody>
                {shown.map((instance) => {
                  const name = instanceName(current?.get(instance.Instance.Id) ?? { Id: instance.Instance.Id });
                  return (
                    <tr key={instance.Instance.Id}>
                      <th scope="row">
                        {name.label}
                        {name.badge && <span className="tag">{name.badge}</span>}
                      </th>
                      <td>{word(t, instance.Health)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
          {next && (
            <button disabled={busy} onClick={() => void load(next)}>
              {t('hostMore')}
            </button>
          )}
        </>
      )}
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
  return (
    <main className="hosts" hidden={!visible}>
      <section>
        <div className="section-head host-roster-head">
          <h2>{t('attentionTitle')}</h2>
          <button
            type="button"
            aria-haspopup="dialog"
            disabled={peers.length >= PEER_LIMIT}
            onClick={() => {
              dialog.current?.showModal();
              addressField.current?.focus();
            }}
          >
            <span aria-hidden="true">+</span> {t('hostAdd')}
          </button>
        </div>
        <div className="host-grid">
          <FeedView
            source={source}
            origin={location.origin}
            host={api}
            api={api}
            t={t}
            read={visible && supports(api, 'AttentionView') && api.holds('Sessions:Read')}
            open={open}
          />
          {peers.map((peer) => (
            <FeedView
              key={peer.origin}
              source={peer}
              origin={peer.origin}
              host={peer}
              t={t}
              read
              remove={() => setPeers((old) => old.filter((item) => item !== peer))}
            />
          ))}
        </div>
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
      </section>
      {visible && <HealthView api={api} t={t} report={report} />}
    </main>
  );
}
