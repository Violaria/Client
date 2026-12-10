import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import type { KeyIssued, KeyView, PrincipalAccess, PrincipalView, Scope } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { formatDate, stateText } from '../../l10n.ts';
import {
  createPrincipal,
  grantOf,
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

type Grants = Record<(typeof resources)[number], string>;
const noGrants: Grants = { models: '', recipes: '', workspaces: '' };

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
          {t(resource === 'models' ? 'accessModels' : resource === 'recipes' ? 'accessRecipes' : 'accessWorkspaces')}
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
    scopes: scopes.filter((scope) => chosen.includes(scope)),
    grants: {
      models: grantOf(grants.models),
      recipes: grantOf(grants.recipes),
      workspaces: grantOf(grants.workspaces),
    },
  };
}
function grantsOf(access: PrincipalAccess): Grants {
  return {
    models: grantText(access.grants.models),
    recipes: grantText(access.grants.recipes),
    workspaces: grantText(access.grants.workspaces),
  };
}

/** One access, read only. */
function AccessView({ t, access }: { t: Translate; access: PrincipalAccess }) {
  return (
    <>
      <details className="access-scope-list">
        <summary>
          {t('accessScopes')} <strong>{access.scopes.length}</strong>
        </summary>
        <ul>
          {access.scopes.map((scope) => (
            <li key={scope}>
              <code>{scope}</code>
            </li>
          ))}
        </ul>
      </details>
      <dl>
        {resources.map((resource) => (
          <div key={resource}>
            <dt>{t(resource === 'models' ? 'modelsTitle' : resource === 'recipes' ? 'recipe' : 'workspace')}</dt>
            <dd>
              {access.grants[resource].kind === 'all' ? t('accessGrantAll') : grantText(access.grants[resource]) || '—'}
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
  t,
  busy,
  principal,
  issue,
  close,
}: {
  t: Translate;
  busy: boolean;
  principal: PrincipalView;
  issue: (key: { name: string; access: PrincipalAccess; expiresAt?: string }) => Promise<KeyIssued | undefined>;
  close: () => void;
}) {
  const [issued, setIssued] = useState<KeyIssued | null>(null);
  const [name, setName] = useState('');
  const [days, setDays] = useState('');
  const [custom, setCustom] = useState(false);
  const [chosen, setChosen] = useState<Scope[]>(principal.access.scopes);
  const [grants, setGrants] = useState<Grants>(grantsOf(principal.access));
  if (issued)
    return (
      <Modal key="issued" title={t('keyIssued', { name: issued.key.name })} close={close}>
        <p>{t('keyShownOnce')}</p>
        <Copied t={t} label="Key" text={issued.secret} />
        <Copied t={t} label={t('keySignIn')} text={`armillary --server ${location.origin} auth login`} />
        <div className="actions">
          <button type="button" className="primary" onClick={close}>
            {t('dismiss')}
          </button>
        </div>
      </Modal>
    );
  return (
    <Modal title={`${t('keyIssue')} · ${principal.id}`} close={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void issue({
            name: name.trim(),
            access: custom ? accessOf(chosen, grants) : principal.access,
            ...(days && { expiresAt: new Date(Date.now() + Number(days) * 86_400_000).toISOString() }),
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
                {t('keyExpiryDays', { count })}
              </option>
            ))}
          </Select>
        </label>
        <label>
          {t('accessTitle')}
          <Select value={custom ? 'custom' : 'same'} onChange={(event) => setCustom(event.target.value === 'custom')}>
            <option value="same">{t('keyAccessSame')}</option>
            <option value="custom">{t('keyAccessCustom')}</option>
          </Select>
        </label>
        {custom && <AccessFields t={t} chosen={chosen} setChosen={setChosen} grants={grants} setGrants={setGrants} />}
        <Actions t={t} busy={busy} close={close} submit={t('keyIssue')} />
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
  const [id, setId] = useState(principal?.id ?? '');
  const [name, setName] = useState(principal?.name ?? '');
  const [chosen, setChosen] = useState<Scope[]>(principal?.access.scopes ?? []);
  const [grants, setGrants] = useState<Grants>(principal ? grantsOf(principal.access) : noGrants);
  const title = principal ? `${t('principalEdit')} · ${principal.id}` : t('principalCreate');
  return (
    <Modal title={title} close={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save(id.trim(), name.trim(), accessOf(chosen, grants));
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
            <tr key={key.keyId}>
              <td>
                {key.name}
                {key.keyId === current && <small>{t('keyCurrent')}</small>}
              </td>
              <td>
                <code>{key.keyId}</code>
              </td>
              <td>
                {key.status === 'expired'
                  ? stateText(t, key.status)
                  : t(key.status === 'revoked' ? 'keyStateRevoked' : 'keyStateActive')}
              </td>
              <td>{key.expiresAt ? formatDate(key.expiresAt) : t('keyExpiryNever')}</td>
              <td>{key.lastUsedAt ? formatDate(key.lastUsedAt) : t('keyUnused')}</td>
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
  const canRead = api.holds('principals:read');
  const canWrite = api.holds('principals:write');
  const [list, setList] = useState<PrincipalView[]>([]);
  const [chosen, setChosen] = useState<PrincipalView | null>(null);
  const [keyList, setKeyList] = useState<KeyView[]>([]);
  const [dialog, setDialog] = useState<'issue' | 'create' | 'edit' | null>(null);
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const credential = identity?.credential;
  const currentKey = credential && credential.kind !== 'localOwner' ? credential.keyId : undefined;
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
      const page = await keys(api, principal.id, after);
      items.push(...page.items);
      after = page.next;
    } while (after);
    if (!mounted.current) return;
    setChosen(principal);
    setKeyList(items);
  }
  /** Reads the principals again and shows `id`, or the caller's own. */
  async function load(id = chosen?.id ?? identity?.principal.id) {
    if (!canRead) return;
    const items: PrincipalView[] = [];
    let after: string | undefined;
    do {
      const page = await principals(api, after);
      items.push(...page.items);
      after = page.next;
    } while (after);
    if (!mounted.current) return;
    setList(items);
    const shown = items.find((principal) => principal.id === id) ?? items[0];
    if (shown) await open(shown);
  }
  function revoke(principal: PrincipalView, key: KeyView) {
    const question = key.keyId === currentKey ? 'keyRevokeCurrent' : 'keyRevokeConfirm';
    if (!confirm(t(question, { key: key.name }))) return;
    void act(async () => {
      await revokeKey(api, principal.id, key.keyId);
      toast(t('keyRevoked', { name: key.name }));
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

  const live = keyList.filter((key) => key.status === 'active');
  const ended = keyList.filter((key) => key.status !== 'active');
  return (
    <main className="access">
      <h1>{t('accessTitle')}</h1>
      {!canRead && identity && (
        <section>
          <h2>{identity.principal.name}</h2>
          <AccessView t={t} access={identity.access} />
        </section>
      )}
      {canRead && (
        <div className="access-desk">
          <section className="access-principals">
            <h2>{t('principalsTitle')}</h2>
            <ul className="index-list">
              {list.map((principal) => (
                <li key={principal.id}>
                  <button
                    aria-current={chosen?.id === principal.id || undefined}
                    disabled={busy}
                    onClick={() => void act(() => open(principal))}
                  >
                    {principal.id}
                    {principal.status !== 'active' && <small>{stateText(t, principal.status)}</small>}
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
                    <button
                      className="primary"
                      disabled={busy || chosen.status !== 'active'}
                      onClick={() => setDialog('issue')}
                    >
                      {t('keyIssue')}
                    </button>
                  )}
                </div>
                {live.length ? (
                  <KeyTable
                    t={t}
                    keys={live}
                    current={currentKey}
                    revoke={canWrite && !busy ? (key) => revoke(chosen, key) : undefined}
                  />
                ) : (
                  <p className="muted">{t('listEmpty')}</p>
                )}
                {!!ended.length && (
                  <details>
                    <summary>{t('keysEnded', { count: ended.length })}</summary>
                    <KeyTable t={t} keys={ended} />
                  </details>
                )}
              </section>
              <section>
                <div className="section-head">
                  <h2>{chosen.name}</h2>
                  {canWrite && (
                    <div className="access-actions">
                      <button type="button" disabled={busy} onClick={() => setDialog('edit')}>
                        {t('principalEdit')}
                      </button>
                      <button
                        type="button"
                        disabled={busy || chosen.id === identity?.principal.id}
                        onClick={() =>
                          void act(async () => {
                            await setEnabled(api, chosen.id, chosen.status !== 'active');
                            await load();
                          })
                        }
                      >
                        {t(chosen.status === 'active' ? 'principalDisable' : 'principalEnable')}
                      </button>
                    </div>
                  )}
                </div>
                <AccessView t={t} access={chosen.access} />
              </section>
            </div>
          )}
        </div>
      )}
      {dialog === 'issue' && chosen && (
        <IssueKey
          t={t}
          busy={busy}
          principal={chosen}
          close={close}
          issue={(key) =>
            act(async () => {
              const issued = await issueKey(api, chosen.id, key);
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
