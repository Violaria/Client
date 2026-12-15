import { useCallback, useEffect, useRef, useState } from 'react';
import type { Folder, PermissionRule, PermissionRuleView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Icon } from '../../app/Menu.tsx';
import { Sidebar } from '../../app/Sidebar.tsx';
import { toast } from '../../app/Toast.tsx';
import { formatDate, type Translate } from '../../l10n.ts';
import { folderLabel, nameFolder } from '../folders/folders.ts';
import { Place } from '../folders/Place.tsx';
import { FormDialog, Segments } from '../inspector/parts.tsx';
import { addPermissionRule, grants, permissionRules, removePermissionRule, ruleLabel } from './client.ts';
import { common, ruleIcons, ruleKind, rulesOf, sameRule, type RuleKind } from './rules.ts';
import { Vacant } from '../../app/Placeholder.tsx';

const kinds = [
  ['command', 'permissionRuleKindCommand'],
  ['path', 'permissionRuleKindPath'],
  ['recipients', 'permissionRuleKindRecipients'],
  ['readOnly', 'permissionRuleKindReadOnly'],
  ['tool', 'permissionRuleKindTool'],
] as const;

/** The rules by which the Host approves requests on its own, one Workspace at a time. */
export function PermissionRules({
  api,
  t,
  report,
  workspaces,
  folders,
  first,
  changed,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  workspaces: string[];
  folders: Folder[];
  /** The Workspace the page opens with. */
  first: string;
  /** Reloads the folders after one is named. */
  changed: () => Promise<void>;
}) {
  const [items, setItems] = useState<PermissionRuleView[]>([]),
    [busy, setBusy] = useState(false),
    [chosen, setChosen] = useState<string>(),
    [adding, setAdding] = useState(false);
  const current = useRef(api);
  const load = useCallback(
    async (change?: () => Promise<unknown>) => {
      setBusy(true);
      try {
        try {
          await change?.();
        } finally {
          const value = await permissionRules(api);
          if (current.current === api) setItems(value.Items);
        }
      } catch (error) {
        if (current.current === api) report(error);
      } finally {
        if (current.current === api) setBusy(false);
      }
    },
    [api],
  );
  useEffect(() => {
    current.current = api;
    setItems([]);
    void load();
  }, [api, load]);
  // A rule may outlive its folder.
  const places = [
    ...new Set([...workspaces, ...folders.map((folder) => folder.Id), ...items.map((item) => item.WorkspaceId)]),
  ];
  const workspace = chosen ?? (places.includes(first) ? first : places[0]);
  // The workspaces of the Host form one group, each device's folders another.
  const devicesOf = [...new Map(folders.map((item) => [item.DeviceId, item.Device])).entries()];
  const groups = [
    { key: 'host', label: t('hostWorkspace'), places: places.filter((id) => !folders.some((item) => item.Id === id)) },
    ...devicesOf.map(([id, name]) => ({
      key: `device:${id}`,
      label: name,
      places: places.filter((place) => folders.some((item) => item.Id === place && item.DeviceId === id)),
    })),
  ].filter((group) => group.places.length);
  const folder = folders.find((item) => item.Id === workspace);
  const within = items.filter((item) => item.WorkspaceId === workspace);
  const allowed = grants(api) && !!workspace;
  const missing = (rules: PermissionRule[]) =>
    rules.filter((rule) => !within.some((item) => !item.SessionId && sameRule(item.Rule, rule)));
  const add = (rules: PermissionRule[]) =>
    load(async () => {
      for (const rule of missing(rules)) await addPermissionRule(api, rule, workspace!);
      toast(t('permissionRuleAdded'));
    });
  const offered = allowed
    ? common
        .map((entry) => ({ ...entry, rules: rulesOf(entry.kind, entry.text, true) }))
        .filter((entry) => missing(entry.rules).length)
    : [];
  return (
    <main className="configuration permission-rules">
      <Sidebar
        t={t}
        title={t('permissionRuleTitle')}
        refresh={() => void load()}
        rows={groups.map((group) => ({
          key: group.key,
          label: group.label,
          items: group.places.map((id) => {
            const at = folders.find((item) => item.Id === id);
            const count = items.filter((item) => item.WorkspaceId === id).length;
            return {
              key: id,
              label: at ? folderLabel(at) : id,
              ...(count ? { badge: String(count) } : {}),
              current: id === workspace,
              select: () => setChosen(id),
            };
          }),
        }))}
      />
      <section className="config-editor" aria-busy={busy}>
        {workspace && (
          <header className="rule-head">
            <div className="rule-place">
              {folder ? (
                <FolderTitle
                  key={`${folder.Id}:${folder.Name ?? ''}`}
                  api={api}
                  t={t}
                  folder={folder}
                  saved={async () => {
                    await changed();
                    toast(t('workspaceNamed'));
                  }}
                  report={report}
                />
              ) : (
                <h2>{workspace}</h2>
              )}
              <Place folder={folder} workspace={workspace} t={t} />
            </div>
            {allowed && (
              <button type="button" className="primary" onClick={() => setAdding(true)}>
                <Icon name="plus" />
                {t('permissionRuleNew')}
              </button>
            )}
          </header>
        )}
        {within.length > 0 && (
          <div className="info-rows">
            {within.map((item) => {
              const kind = ruleKind(item.Rule);
              return (
                <div
                  key={item.Id}
                  className="info-row"
                  title={t('permissionRuleGrantedBy', { Who: item.CreatedBy, Time: formatDate(item.CreatedAtUnixMs) })}
                >
                  <Icon name={ruleIcons[kind]} />
                  <span className="info-text">
                    {kind === 'command' || kind === 'path' ? (
                      <code className="info-title">{ruleLabel(item.Rule, t)}</code>
                    ) : (
                      <span className="info-title">{ruleLabel(item.Rule, t)}</span>
                    )}
                  </span>
                  {item.SessionId && (
                    <span className="tag">{t('permissionRuleSession', { Session: item.SessionId.slice(0, 8) })}</span>
                  )}
                  {api.holds('Approvals:Write') && (
                    <button
                      type="button"
                      className="icon-button"
                      title={t('permissionRuleDelete')}
                      aria-label={t('permissionRuleDelete')}
                      disabled={busy}
                      onClick={() => void load(() => removePermissionRule(api, item.Id))}
                    >
                      <Icon name="trash" />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        )}
        {offered.length > 0 && (
          <section className="rule-common" aria-label={t('permissionRuleCommon')}>
            <h2>{t('permissionRuleCommon')}</h2>
            <div className="rule-cards">
              {offered.map(({ kind, text, rules }) => (
                <button
                  key={kind + text}
                  type="button"
                  className="rule-card"
                  disabled={busy}
                  onClick={() => void add(rules)}
                >
                  <Icon name={ruleIcons[kind]} />
                  <span className="info-text">
                    <strong>
                      {kind === 'readOnly'
                        ? t('permissionRuleReadOnly')
                        : kind === 'path'
                          ? t('permissionRuleEdits')
                          : t('permissionRuleRun')}
                    </strong>
                    <code>{kind === 'readOnly' ? 'ls · cat · git status' : kind === 'path' ? text : `${text} …`}</code>
                  </span>
                  <Icon name="plus" />
                </button>
              ))}
            </div>
          </section>
        )}
        {!busy && !within.length && !offered.length && <Vacant icon="shield" label={t('permissionRuleEmpty')} />}
      </section>
      {adding && (
        <RuleForm
          t={t}
          close={() => setAdding(false)}
          add={(rules) => {
            setAdding(false);
            void add(rules);
          }}
        />
      )}
    </main>
  );
}

function RuleForm({ t, close, add }: { t: Translate; close: () => void; add: (rules: PermissionRule[]) => void }) {
  const [kind, setKind] = useState<RuleKind>('command'),
    [text, setText] = useState(''),
    [more, setMore] = useState(true);
  const rules = rulesOf(kind, text, more);
  return (
    <FormDialog label={t('permissionRuleNew')} close={close}>
      <form
        className="rule-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (rules.length) add(rules);
        }}
      >
        <Segments
          label={t('permissionRuleCovers')}
          items={kinds.map(([key, label]) => [key, t(label)] as const)}
          value={kind}
          choose={(next) => {
            setKind(next);
            setText('');
          }}
        />
        {kind !== 'readOnly' && (
          <input
            key={kind}
            autoFocus
            spellCheck={false}
            value={text}
            aria-label={t('permissionRuleCovers')}
            placeholder={
              kind === 'command'
                ? 'git commit'
                : kind === 'path'
                  ? 'src/**'
                  : kind === 'recipients'
                    ? '*@example.com'
                    : 'Edit'
            }
            onChange={(event) => setText(event.target.value)}
          />
        )}
        {kind === 'command' && (
          <label className="check">
            <input type="checkbox" checked={more} onChange={(event) => setMore(event.target.checked)} />
            {t('permissionRuleMore')}
          </label>
        )}
        {rules.length > 0 && (
          <ul className="rule-preview">
            {rules.map((rule) => (
              <li key={rule.Tool}>
                <code>{ruleLabel(rule, t)}</code>
              </li>
            ))}
          </ul>
        )}
        <div className="actions">
          <button type="button" className="quiet" onClick={close}>
            {t('apiKeyCancel')}
          </button>
          <button className="primary" disabled={!rules.length}>
            {t('permissionRuleNew')}
          </button>
        </div>
      </form>
    </FormDialog>
  );
}

/** The name of a folder, edited in place; empty gives it back the last part of its path. */
function FolderTitle({
  api,
  t,
  folder,
  saved,
  report,
}: {
  api: Api;
  t: Translate;
  folder: Folder;
  saved: () => Promise<void>;
  report: (error: unknown) => void;
}) {
  const [name, setName] = useState(folder.Name ?? '');
  const [busy, setBusy] = useState(false);
  const fallback = folder.Path.split(/[\\/]/).filter(Boolean).pop() ?? folder.Path;
  async function save() {
    if (busy || name.trim() === (folder.Name ?? '')) return;
    setBusy(true);
    try {
      await nameFolder(api, folder, name);
      await saved();
    } catch (error) {
      report(error);
      setName(folder.Name ?? '');
    } finally {
      setBusy(false);
    }
  }
  return (
    <input
      className="title-input"
      value={name}
      placeholder={fallback}
      maxLength={64}
      disabled={busy || !api.holds('Sessions:Write')}
      aria-label={t('workspaceName')}
      title={t('workspaceName')}
      onChange={(event) => setName(event.target.value)}
      onBlur={() => void save()}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') {
          setName(folder.Name ?? '');
          event.currentTarget.blur();
        }
      }}
    />
  );
}
