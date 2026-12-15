import { useCallback, useEffect, useRef, useState } from 'react';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { EditorActions } from '../../app/EditorActions.tsx';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { Sidebar, type SidebarRow } from '../../app/Sidebar.tsx';
import { ApiKey } from '../configuration/ApiKey.tsx';
import { equal, object, type Data } from '../configuration/editor.ts';
import { driverName, instanceName, instanceNameProblem } from '../configuration/instanceName.ts';
import { inUseMessage } from '../configuration/deletion.ts';
import { randomId } from '../../id.ts';
import { InstanceStatus } from '../gateway/Gateway.tsx';
import { Choices, TextField } from '../knowledge/Knowledge.tsx';
import {
  addMailbox,
  deleteMailbox,
  exactOf,
  found as foundIn,
  loadMailboxes,
  saveMailbox,
  type Found,
  type Mailbox,
  type Mailboxes,
} from './client.ts';
import { Vacant } from '../../app/Placeholder.tsx';

interface Props {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  changed: () => Promise<void>;
}
/** The name of a mailbox, which recipes and triggers choose it by. */
const NAME = /^[A-Za-z][A-Za-z0-9_-]{0,63}$/;
const ENDPOINT_EXAMPLE = 'https://mail.example.com';

/** The mailboxes of the Host: the account of each on a mail service, and what recipes may do with it. */
export function Mail({ api, t, report, changed }: Props) {
  const [mailboxes, setMailboxes] = useState<Mailboxes | null>(null),
    [chosen, setChosen] = useState<string | null>(null),
    [busy, setBusy] = useState(false),
    [adding, setAdding] = useState(false),
    [found, setFound] = useState<Record<string, Found>>({});
  const current = useRef(api);
  const load = useCallback(async () => {
    const value = await loadMailboxes(api);
    if (current.current === api) setMailboxes(value);
  }, [api]);
  useEffect(() => {
    current.current = api;
    setMailboxes(null);
    setFound({});
    void load().catch(report);
  }, [api, load]);
  async function change(act: () => Promise<unknown>, next?: string | null) {
    setBusy(true);
    try {
      await act();
      if (next !== undefined) setChosen(next);
      return true;
    } catch (error) {
      report(error);
      return false;
    } finally {
      try {
        await load();
        await changed();
      } catch (error) {
        report(error);
      }
      setBusy(false);
    }
  }
  const writable = api.holds('Configuration:Write');
  const boxes = mailboxes?.boxes ?? [];
  const box = boxes.find((item) => item.instance.Id === chosen) ?? boxes[0];
  const rows: SidebarRow[] = boxes.map((item) => {
    const id = String(item.instance.Id);
    return {
      key: id,
      ...instanceName(item.instance),
      current: box?.instance.Id === id,
      select: () => setChosen(id),
    };
  });
  return (
    <main className="configuration knowledge mail">
      <Sidebar
        t={t}
        title={t('mailTitle')}
        {...(writable && {
          add: {
            label: t('mailAdd'),
            disabled: !mailboxes || busy || !mailboxes.drivers.length,
            select: () => setAdding(true),
          },
        })}
        rows={rows}
      />
      {!mailboxes ? (
        <section className="config-editor" aria-busy="true" />
      ) : box ? (
        <MailboxEditor
          key={`${String(box.instance.Id)}@${String(box.instance.Revision)}@${String(box.binding?.Revision ?? 0)}`}
          api={api}
          t={t}
          report={report}
          mailboxes={mailboxes}
          box={box}
          busy={busy}
          found={found[String(box.instance.Id)]}
          observe={(result) => setFound((value) => ({ ...value, [String(box.instance.Id)]: foundIn(result) }))}
          change={change}
        />
      ) : (
        <section className="config-editor">
          <Vacant icon="mail" label={t('mailEmpty')} />
        </section>
      )}
      {mailboxes && adding && (
        <NewMailbox
          t={t}
          mailboxes={mailboxes}
          busy={busy}
          close={() => setAdding(false)}
          add={async (value) => {
            if (await change(() => addMailbox(api, mailboxes, value), value.id)) setAdding(false);
          }}
        />
      )}
    </main>
  );
}

function NewMailbox({
  t,
  mailboxes,
  busy,
  close,
  add,
}: {
  t: Translate;
  mailboxes: Mailboxes;
  busy: boolean;
  close: () => void;
  add: (box: { id: string; name: string; driver: string; endpoint: string }) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const driver = mailboxes.drivers[0] ?? '';
  const [name, setName] = useState(''),
    [endpoint, setEndpoint] = useState('');
  useEffect(() => dialog.current?.showModal(), []);
  const problem = !NAME.test(name)
    ? t('mailNameInvalid')
    : mailboxes.bindingIds.has(name) || instanceNameProblem(name, driver, mailboxes.instances) === 'instanceTaken'
      ? t('mailNameTaken', { Name: name })
      : undefined;
  const valid = URL.canParse(endpoint);
  return (
    <dialog ref={dialog} className="branch-dialog knowledge-dialog" onClose={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!problem && valid) void add({ id: randomId(), name, driver, endpoint: endpoint.replace(/\/+$/, '') });
        }}
      >
        <h3>{t('mailAdd')}</h3>
        <label>
          {t('mailName')}
          <input
            value={name}
            autoFocus
            placeholder="Mailbox"
            maxLength={64}
            aria-invalid={!!name && !!problem}
            onChange={(event) => setName(event.target.value.trim())}
          />
        </label>
        {name && problem && <p className="muted">{problem}</p>}
        <label>
          {t('mailEndpoint')}
          <input
            value={endpoint}
            type="url"
            placeholder={ENDPOINT_EXAMPLE}
            onChange={(event) => setEndpoint(event.target.value.trim())}
          />
        </label>
        <div className="actions">
          <button type="button" className="quiet" onClick={close}>
            {t('apiKeyCancel')}
          </button>
          <button className="primary" disabled={busy || !!problem || !valid}>
            {t('mailAdd')}
          </button>
        </div>
      </form>
    </dialog>
  );
}

function MailboxEditor({
  api,
  t,
  report,
  mailboxes,
  box,
  busy,
  found,
  observe,
  change,
}: Omit<Props, 'changed'> & {
  mailboxes: Mailboxes;
  box: Mailbox;
  busy: boolean;
  found: Found | undefined;
  observe: (result: unknown) => void;
  change: (act: () => Promise<unknown>, next?: string | null) => Promise<boolean>;
}) {
  const saved = object(box.binding?.Parameters) ? box.binding.Parameters : {};
  const [instance, setInstance] = useState<Data>(box.instance),
    [draft, setDraft] = useState<Data>(saved);
  const id = String(box.instance.Id);
  const { label, badge } = instanceName(box.instance);
  const writable = api.holds('Configuration:Write');
  const valid = URL.canParse(String(instance.Endpoint));
  const set = (key: string, value: unknown) =>
    setDraft((was) => {
      const next = { ...was, [key]: value };
      if (value === undefined) delete next[key];
      return next;
    });
  const save = async (account: Data, parameters: Data) => {
    if (await change(() => saveMailbox(api, mailboxes, box, account, parameters), id)) toast(t('configPublished'));
  };
  const folders = found?.folders ?? [];
  const chosen = Array.isArray(draft.Mailboxes) ? (draft.Mailboxes as string[]) : folders.map((item) => item.id);
  const identity = typeof draft.Identity === 'string' ? draft.Identity : '';
  const identities = found?.identities ?? [];
  return (
    <section className="config-editor">
      <header className="editor-head">
        <div className="editor-title">
          <h2>{String(box.binding?.Id ?? label)}</h2>
          {badge && <span className="tag">{badge}</span>}
          <span className="tag">{driverName(String(box.instance.Driver))}</span>
        </div>
        {writable && (
          <EditorActions
            t={t}
            items={[
              supports(api, 'ConfigDeletion') && {
                label: t('configDelete'),
                icon: 'trash',
                danger: true,
                disabled: busy,
                select: async () => {
                  if (!(await confirmAction(t('mailDeleteConfirm', { Name: label }), t('configDelete')))) return;
                  void change(
                    () =>
                      deleteMailbox(api, box).catch((error: unknown) => {
                        const refused = inUseMessage(t, error, label);
                        if (!refused) throw error;
                        toast(refused, 'bad');
                      }),
                    null,
                  );
                },
              },
            ]}
            save={{
              disabled: busy || !valid || (equal(instance, box.instance) && equal(draft, saved) && !!box.binding),
              select: () => void save(instance, draft),
            }}
          />
        )}
      </header>
      <InstanceStatus
        api={api}
        t={t}
        report={report}
        instance={exactOf(box.instance)}
        models={false}
        observed={observe}
        tiles={
          <ApiKey
            api={api}
            t={t}
            report={report}
            instance={id}
            secretRef={typeof box.instance.SecretRef === 'string' ? box.instance.SecretRef : undefined}
            use={(secretRef) => void save({ ...instance, SecretRef: secretRef }, draft)}
            tile
          />
        }
      />
      <div className="knowledge-fields">
        <TextField
          label={t('mailEndpoint')}
          value={String(instance.Endpoint ?? '')}
          placeholder={ENDPOINT_EXAMPLE}
          invalid={!valid}
          change={(value) => setInstance((was) => ({ ...was, Endpoint: value.trim() }))}
        />
        <div className="config-field">
          <label>
            {t('mailIdentity')}
            <Select value={identity} onChange={(event) => set('Identity', event.target.value || undefined)}>
              <option value="">{found?.account ?? '—'}</option>
              {identity && !identities.some((item) => item.email === identity) && (
                <option value={identity}>{identity}</option>
              )}
              {identities
                .filter((item) => item.email !== found?.account)
                .map((item) => (
                  <option key={item.email} value={item.email}>
                    {item.name ? `${item.name} <${item.email}>` : item.email}
                  </option>
                ))}
            </Select>
          </label>
        </div>
        <TextField
          wide
          label={t('mailDescription')}
          value={String(draft.Description ?? '')}
          max={1024}
          change={(value) => set('Description', value.trim() ? value : undefined)}
        />
      </div>
      {found && folders.length > 0 && (
        <Choices
          t={t}
          title={t('mailFolders')}
          busy={false}
          failed={false}
          retry={() => {}}
          choices={folders.map((item) => ({
            value: item.id,
            label: item.name,
            ...(item.messages !== undefined ? { count: item.messages } : {}),
          }))}
          chosen={chosen}
          change={(value) =>
            set(
              'Mailboxes',
              folders.every((item) => value.includes(item.id)) || !value.length ? undefined : (value as string[]),
            )
          }
        />
      )}
    </section>
  );
}
