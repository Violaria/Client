import { useEffect, useRef, useState, type ReactNode } from 'react';
import { RateFields, RateSummary, RateUsage } from '../gateway/RateLimits.tsx';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import type { KeyIssued, KeyView, PrincipalAccess, PrincipalView, Scope } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { formatDate, stateText } from '../../l10n.ts';
import {
  createPrincipal,
  grantOf,
  grantableModels,
  modelAccess,
  modelScopes,
  grantText,
  issueKey,
  keys,
  principals,
  resources,
  revokeKey,
  scopes,
  setAccess,
  setEnabled,
} from './client.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

type Grants = Record<(typeof resources)[number], string>;
const noGrants: Grants = { Models: '', Recipes: '', Workspaces: '', Phones: '' };

/** Scope checkboxes and grant fields of one access. */
function AccessFields({
  t,
  chosen,
  setChosen,
  grants,
  setGrants,
}: {
  t: Translate;
  chosen: Scope[];
  setChosen: (scopes: Scope[]) => void;
  grants: Grants;
  setGrants: (grants: Grants) => void;
}) {
  return (
    <>
      <fieldset className="scopes">
        <legend>{t('accessScopes')}</legend>
        {scopes.map((scope) => (
          <label key={scope} className="check">
            <input
              type="checkbox"
              checked={chosen.includes(scope)}
              onChange={(event) =>
                setChosen(event.target.checked ? [...chosen, scope] : chosen.filter((held) => held !== scope))
              }
            />
            <code>{scope}</code>
          </label>
        ))}
      </fieldset>
      {resources.map((resource) => (
        <label key={resource}>
          {t(
            resource === 'Phones'
              ? 'phoneNoun'
              : resource === 'Models'
                ? 'accessModels'
                : resource === 'Recipes'
                  ? 'accessRecipes'
                  : 'accessWorkspaces',
          )}
          <input
            value={grants[resource]}
            onChange={(event) => setGrants({ ...grants, [resource]: event.target.value })}
          />
        </label>
      ))}
    </>
  );
}
function accessOf(chosen: Scope[], grants: Grants): PrincipalAccess {
  return {
    Scopes: scopes.filter((scope) => chosen.includes(scope)),
    Grants: {
      Models: grantOf(grants.Models),
      Recipes: grantOf(grants.Recipes),
      Workspaces: grantOf(grants.Workspaces),
      ...(grants.Phones.trim() ? { Phones: grantOf(grants.Phones) } : {}),
    },
  };
}
function grantsOf(access: PrincipalAccess): Grants {
  return {
    Models: grantText(access.Grants.Models),
    Recipes: grantText(access.Grants.Recipes),
    Workspaces: grantText(access.Grants.Workspaces),
    Phones: grantText(access.Grants.Phones),
  };
}

/** One access, read only. */
function AccessView({ t, access }: { t: Translate; access: PrincipalAccess }) {
  return (
    <>
      <details className="access-scope-list">
        <summary>
          {t('accessScopes')} <strong>{access.Scopes.length}</strong>
        </summary>
        <ul>
          {access.Scopes.map((scope) => (
            <li key={scope}>
              <code>{scope}</code>
            </li>
          ))}
        </ul>
      </details>
      <dl>
        {access.Rate && <RateSummary t={t} value={access.Rate} />}
        {resources.map((resource) => (
          <div key={resource}>
            <dt>
              {t(
                resource === 'Phones'
                  ? 'phoneNoun'
                  : resource === 'Models'
                    ? 'modelsTitle'
                    : resource === 'Recipes'
                      ? 'recipe'
                      : 'workspace',
              )}
            </dt>
            <dd>
              {access.Grants[resource]?.Kind === 'All'
                ? t('accessGrantAll')
                : grantText(access.Grants[resource]) || '—'}
            </dd>
          </div>
        ))}
      </dl>
    </>
  );
}

/** A dialog of this page, open while it is mounted. */
function Modal({ title, close, children }: { title: string; close: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} className="branch-dialog access-dialog" aria-label={title} onClose={close}>
      <h3>{title}</h3>
      {children}
    </dialog>
  );
}
function Actions({ t, busy, close, submit }: { t: Translate; busy: boolean; close: () => void; submit: string }) {
  return (
    <div className="actions">
      <button type="button" className="quiet" onClick={close}>
        {t('apiKeyCancel')}
      </button>
      <button className="primary" disabled={busy}>
        {submit}
      </button>
    </div>
  );
}

/** A text the operator takes elsewhere. */
function Copied({ t, label, text }: { t: Translate; label: string; text: string }) {
  return (
    <label className="copied-field">
      {label}
      <span>
        <input readOnly value={text} onFocus={(event) => event.target.select()} spellCheck={false} />
        {navigator.clipboard && (
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard.writeText(text).then(() => toast(t('keyCopied')));
            }}
          >
            {t('keyCopy')}
          </button>
        )}
      </span>
    </label>
  );
}

/** The days after which a key may be set to expire. */
const lifetimes = [30, 90, 365] as const;

/** Issues a key of a principal and shows it once. */
function IssueKey({
  models,
  t,
  busy,
  principal,
  issue,
  close,
}: {
  t: Translate;
  busy: boolean;
  principal: PrincipalView;
  models: string[] | null;
  issue: (key: { Name: string; Access: PrincipalAccess; ExpiresAt?: string }) => Promise<KeyIssued | undefined>;
  close: () => void;
}) {
  const [selected, setSelected] = useState<string[]>([]);
  const [filter, setFilter] = useState('');
  const [issued, setIssued] = useState<KeyIssued | null>(null);
  const [name, setName] = useState('');
  const [days, setDays] = useState('');
  const [custom, setCustom] = useState(false);
  const [chosen, setChosen] = useState<Scope[]>(principal.Access.Scopes);
  const [grants, setGrants] = useState<Grants>(grantsOf(principal.Access));
  if (issued)
    return (
      <Modal key="issued" title={t('keyIssued', { Name: issued.Key.Name })} close={close}>
        <p>{t('keyShownOnce')}</p>
        <Copied t={t} label="Key" text={issued.Secret} />
        <Copied t={t} label={t('modelBaseUrl')} text={new URL('/Api/V3', window.location.origin).href} />
        <Copied t={t} label={t('compatBaseUrl')} text={new URL('/v1', window.location.origin).href} />
        {models ? (
          <p className="muted">{t('modelKeyGuide')}</p>
        ) : (
          <>
            <p className="muted">{t('compatKeyGuide')}</p>
            <Copied t={t} label={t('keySignIn')} text={`armillary --server ${location.origin} auth login`} />
          </>
        )}
        <div className="actions">
          <button type="button" className="primary" onClick={close}>
            {t('dismiss')}
          </button>
        </div>
      </Modal>
    );
  return (
    <Modal title={`${t(models ? 'modelKeyIssue' : 'keyIssue')} · ${principal.Id}`} close={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (models && !selected.length) return;
          void issue({
            Name: name.trim(),
            Access: models ? modelAccess(selected) : custom ? accessOf(chosen, grants) : principal.Access,
            ...(days && { ExpiresAt: new Date(Date.now() + Number(days) * 86_400_000).toISOString() }),
          }).then((result) => result && setIssued(result));
        }}
      >
        <label>
          {t('keyName')}
          <input value={name} onChange={(event) => setName(event.target.value)} pattern=".*\S.*" required autoFocus />
        </label>
        <label>
          {t('keyExpiry')}
          <Select value={days} onChange={(event) => setDays(event.target.value)}>
            <option value="">{t('keyExpiryNever')}</option>
            {lifetimes.map((count) => (
              <option key={count} value={count}>
                {t('keyExpiryDays', { Count: count })}
              </option>
            ))}
          </Select>
        </label>
        {models ? (
          <>
            <p className="muted">{t('modelKeyScope')}</p>
            {models.length > 6 && (
              <input
                type="search"
                placeholder={t('modelKeyFilter')}
                aria-label={t('modelKeyFilter')}
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
              />
            )}
            <fieldset className="scopes model-grants">
              <legend>{t('modelKeySelection', { Count: selected.length })}</legend>
              {!models.length && <span>{t('modelKeyEmpty')}</span>}
              {models
                .filter((m) => m.toLowerCase().includes(filter.trim().toLowerCase()))
                .map((m) => (
                  <label key={m} className="check">
                    <input
                      type="checkbox"
                      checked={selected.includes(m)}
                      onChange={(e) =>
                        setSelected(e.target.checked ? [...selected, m] : selected.filter((v) => v !== m))
                      }
                    />
                    <code>{m}</code>
                  </label>
                ))}
            </fieldset>
          </>
        ) : (
          <>
            <label>
              {t('accessTitle')}
              <Select
                value={custom ? 'custom' : 'same'}
                onChange={(event) => setCustom(event.target.value === 'custom')}
              >
                <option value="same">{t('keyAccessSame')}</option>
                <option value="custom">{t('keyAccessCustom')}</option>
              </Select>
            </label>
            {custom && (
              <AccessFields t={t} chosen={chosen} setChosen={setChosen} grants={grants} setGrants={setGrants} />
            )}
          </>
        )}
        <Actions
          t={t}
          busy={busy || (!!models && !selected.length)}
          close={close}
          submit={t(models ? 'modelKeyIssue' : 'keyIssue')}
        />
      </form>
    </Modal>
  );
}

/** Creates a principal, or edits the access of `principal`. */
function PrincipalForm({
  t,
  busy,
  principal,
  save,
  close,
}: {
  t: Translate;
  busy: boolean;
  principal?: PrincipalView;
  save: (id: string, name: string, access: PrincipalAccess) => void;
  close: () => void;
}) {
  const [id, setId] = useState(principal?.Id ?? '');
  const [name, setName] = useState(principal?.Name ?? '');
  const [chosen, setChosen] = useState<Scope[]>(principal?.Access.Scopes ?? []);
  const [grants, setGrants] = useState<Grants>(principal ? grantsOf(principal.Access) : noGrants);
  const [rate, setRate] = useState(principal?.Access.Rate);
  const title = principal ? `${t('principalEdit')} · ${principal.Id}` : t('principalCreate');
  return (
    <Modal title={title} close={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save(id.trim(), name.trim(), { ...accessOf(chosen, grants), ...(rate ? { Rate: rate } : {}) });
        }}
      >
        {!principal && (
          <>
            <label>
              {t('principalId')}
              <input value={id} onChange={(event) => setId(event.target.value)} required autoFocus />
            </label>
            <label>
              {t('displayName')}
              <input value={name} onChange={(event) => setName(event.target.value)} required />
            </label>
          </>
        )}
        <AccessFields t={t} chosen={chosen} setChosen={setChosen} grants={grants} setGrants={setGrants} />
        <strong>{t('gatewayRateLimits')}</strong>
        <RateFields t={t} value={rate} change={setRate} />
        <Actions t={t} busy={busy} close={close} submit={t(principal ? 'save' : 'principalCreate')} />
      </form>
    </Modal>
  );
}

function KeyTable({
  t,
  keys,
  current,
  revoke,
}: {
  t: Translate;
  keys: KeyView[];
  /** The key the operator is signed in with. */
  current?: string;
  revoke?: (key: KeyView) => void;
}) {
  return (
    <div className="key-table">
      <table>
        <thead>
          <tr>
            <th>{t('keyName')}</th>
            <th>{t('keyId')}</th>
            <th>{t('status')}</th>
            <th>{t('keyExpiry')}</th>
            <th>{t('keyLastUsed')}</th>
            {revoke && <th />}
          </tr>
        </thead>
        <tbody>
          {keys.map((key) => (
            <tr key={key.KeyId}>
              <td>
                {key.DeviceId ? t('deviceCredential', { Name: key.Name }) : key.Name}
                {key.KeyId === current && <small>{t('keyCurrent')}</small>}
              </td>
              <td>
                <code>{key.KeyId}</code>
              </td>
              <td>
                {key.Status === 'Expired'
                  ? stateText(t, key.Status)
                  : t(key.Status === 'Revoked' ? 'keyStateRevoked' : 'keyStateActive')}
              </td>
              <td>{key.ExpiresAt ? formatDate(key.ExpiresAt) : t('keyExpiryNever')}</td>
              <td>{key.LastUsedAt ? formatDate(key.LastUsedAt) : t('keyUnused')}</td>
              {revoke && (
                <td>
                  <button type="button" className="danger" onClick={() => revoke(key)}>
                    {t('keyRevoke')}
                  </button>
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** The caller's identity and, for a caller that may read them, the principals and their keys. */
export function Access({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const identity = api.identity;
  const canRead = api.holds('Principals:Read');
  const canWrite = api.holds('Principals:Write');
  const [list, setList] = useState<PrincipalView[]>([]);
  const [chosen, setChosen] = useState<PrincipalView | null>(null);
  const [keyList, setKeyList] = useState<KeyView[]>([]);
  const [models, setModels] = useState<string[] | null>(null);
  const [dialog, setDialog] = useState<'models' | 'issue' | 'create' | 'edit' | null>(null);
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const credential = identity?.Credential;
  const currentKey = credential && credential.Kind !== 'LocalOwner' ? credential.KeyId : undefined;
  const close = () => setDialog(null);

  async function act<T>(work: () => Promise<T>): Promise<T | undefined> {
    setBusy(true);
    try {
      return await work();
    } catch (error) {
      report(error);
      return undefined;
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  async function open(principal: PrincipalView) {
    const items: KeyView[] = [];
    let after: string | undefined;
    do {
      const page = await keys(api, principal.Id, after);
      items.push(...page.Items);
      after = page.Next;
    } while (after);
    if (!mounted.current) return;
    setChosen(principal);
    setKeyList(items);
  }
  /** Reads the principals again and shows `id`, or the caller's own. */
  async function load(id = chosen?.Id ?? identity?.Principal.Id) {
    if (!canRead) return;
    const items: PrincipalView[] = [];
    let after: string | undefined;
    do {
      const page = await principals(api, after);
      items.push(...page.Items);
      after = page.Next;
    } while (after);
    if (!mounted.current) return;
    setList(items);
    const shown = items.find((principal) => principal.Id === id) ?? items[0];
    if (shown) await open(shown);
  }
  async function revoke(principal: PrincipalView, key: KeyView) {
    const question = key.KeyId === currentKey ? 'keyRevokeCurrent' : 'keyRevokeConfirm';
    if (!(await confirmAction(t(question, { Key: key.Name }), t('keyRevoke')))) return;
    void act(async () => {
      await revokeKey(api, principal.Id, key.KeyId);
      toast(t('keyRevoked', { Name: key.Name }));
      await open(principal);
    });
  }
  useEffect(() => {
    mounted.current = true;
    load().catch(report);
    return () => {
      mounted.current = false;
    };
  }, [api]);

  const live = keyList.filter((key) => key.Status === 'Active');
  const ended = keyList.filter((key) => key.Status !== 'Active');
  return (
    <main className="access">
      <h1>{t('accessTitle')}</h1>
      {!canRead && identity && (
        <section>
          <h2>{identity.Principal.Name}</h2>
          <AccessView t={t} access={identity.Access} />
        </section>
      )}
      {canRead && (
        <div className="access-desk">
          <section className="access-principals">
            <h2>{t('principalsTitle')}</h2>
            <ul className="index-list">
              {list.map((principal) => (
                <li key={principal.Id}>
                  <button
                    aria-current={chosen?.Id === principal.Id || undefined}
                    disabled={busy}
                    onClick={() => void act(() => open(principal))}
                  >
                    {principal.Id}
                    {principal.Status !== 'Active' && <small>{stateText(t, principal.Status)}</small>}
                  </button>
                </li>
              ))}
            </ul>
            {canWrite && (
              <button type="button" onClick={() => setDialog('create')}>
                {t('principalCreate')}
              </button>
            )}
          </section>
          {chosen && (
            <div className="access-detail">
              <section>
                <div className="section-head">
                  <h2>{t('keysTitle')}</h2>
                  {canWrite && (
                    <div className="actions">
                      <button
                        className="primary"
                        disabled={
                          busy ||
                          chosen.Status !== 'Active' ||
                          !modelScopes.every((scope) => api.holds(scope) && chosen.Access.Scopes.includes(scope))
                        }
                        onClick={() =>
                          void act(async () => {
                            const ids = await grantableModels(api, chosen.Access);
                            setModels(ids);
                            setDialog('models');
                          })
                        }
                      >
                        {t('modelKeyIssue')}
                      </button>
                      <button disabled={busy || chosen.Status !== 'Active'} onClick={() => setDialog('issue')}>
                        {t('keyIssue')}
                      </button>
                    </div>
                  )}
                </div>
                <Copied t={t} label={t('modelBaseUrl')} text={new URL('/Api/V3', window.location.origin).href} />
                <Copied t={t} label={t('compatBaseUrl')} text={new URL('/v1', window.location.origin).href} />
                {live.length ? (
                  <KeyTable
                    t={t}
                    keys={live}
                    current={currentKey}
                    revoke={canWrite && !busy ? (key) => revoke(chosen, key) : undefined}
                  />
                ) : (
                  <Vacant icon="key" label={t('listEmpty')} />
                )}
                {!!ended.length && (
                  <details>
                    <summary>{t('keysEnded', { Count: ended.length })}</summary>
                    <KeyTable t={t} keys={ended} />
                  </details>
                )}
              </section>
              <section>
                <div className="section-head">
                  <h2>{chosen.Name}</h2>
                  {canWrite && (
                    <div className="access-actions">
                      <button type="button" disabled={busy} onClick={() => setDialog('edit')}>
                        {t('principalEdit')}
                      </button>
                      <button
                        type="button"
                        disabled={busy || chosen.Id === identity?.Principal.Id}
                        onClick={() =>
                          void act(async () => {
                            await setEnabled(api, chosen.Id, chosen.Status !== 'Active');
                            await load();
                          })
                        }
                      >
                        {t(chosen.Status === 'Active' ? 'principalDisable' : 'principalEnable')}
                      </button>
                    </div>
                  )}
                </div>
                <AccessView t={t} access={chosen.Access} />
                {chosen.Access.Rate && api.holds('Gateway:Read') && supports(api, 'ModelGatewayManagement') && (
                  <RateUsage key={chosen.Id} api={api} t={t} id={chosen.Id} report={report} />
                )}
              </section>
            </div>
          )}
        </div>
      )}
      {(dialog === 'issue' || dialog === 'models') && chosen && (
        <IssueKey
          models={dialog === 'models' ? models : null}
          t={t}
          busy={busy}
          principal={chosen}
          close={close}
          issue={(key) =>
            act(async () => {
              const issued = await issueKey(api, chosen.Id, key);
              // The key is shown even if the list cannot be read again.
              open(chosen).catch(report);
              return issued;
            })
          }
        />
      )}
      {dialog === 'create' && (
        <PrincipalForm
          t={t}
          busy={busy}
          close={close}
          save={(id, name, access) =>
            void act(async () => {
              await createPrincipal(api, id, name, access);
              close();
              await load(id);
            })
          }
        />
      )}
      {dialog === 'edit' && chosen && (
        <PrincipalForm
          t={t}
          busy={busy}
          principal={chosen}
          close={close}
          save={(id, _name, access) =>
            void act(async () => {
              await setAccess(api, id, access);
              close();
              await load(id);
            })
          }
        />
      )}
    </main>
  );
}
