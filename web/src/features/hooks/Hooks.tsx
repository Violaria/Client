import { useCallback, useEffect, useRef, useState } from 'react';
import type { Folder, HookDefinition, HookEvent, HookNotice, HookView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import { Icon, type IconName } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import type { Translate } from '../../l10n.ts';
import { folderName } from '../folders/folders.ts';
import { definitions, deleteHook, hookChoices, hooks, saveHook, timeLimit } from './client.ts';
import { HookForm } from './HookForm.tsx';
import { templates } from './templates.ts';

export const eventLabels = {
  PreToolUse: 'hookPreToolUse',
  PostToolUse: 'hookPostToolUse',
  Stop: 'hookStop',
  SessionStart: 'hookSessionStart',
  SessionPause: 'hookSessionPause',
  SessionResume: 'hookSessionResume',
  SessionClose: 'hookSessionClose',
} as const satisfies Record<HookEvent, string>;

/** The points of a turn at which a hook may step in, and what it may do there. */
const stages = [
  { event: 'PreToolUse', icon: 'shield', does: ['hookDeny', 'hookAsk'] },
  { event: 'PostToolUse', icon: 'eye', does: ['hookFeedback'] },
  { event: 'Stop', icon: 'stop', does: ['hookContinue'] },
] as const satisfies { event: HookEvent; icon: IconName; does: string[] }[];

/** The hook that asked for an approval and its message. */
export function HookRequest({ notice, t }: { notice: HookNotice | undefined; t: Translate }) {
  return notice ? <p>{t('hookNotice', { Hook: notice.Hook, Message: notice.Message })}</p> : null;
}

/** A hook of a local plugin, or one published as configuration. */
type Shown = { view: HookView; own?: HookDefinition };

export function Hooks({
  api,
  t,
  report,
  workspaces,
  folders,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  workspaces: string[];
  folders: Folder[];
}) {
  const [views, setViews] = useState<HookView[]>([]),
    [own, setOwn] = useState<HookDefinition[]>([]),
    [busy, setBusy] = useState(false),
    [choices, setChoices] = useState<{ decisions: string[]; recipes: string[] }>({ decisions: [], recipes: [] }),
    // The hook in the form, and the revision it replaces.
    [open, setOpen] = useState<{ hook: HookDefinition; saved?: HookDefinition }>();
  const current = useRef(api);
  // Whether the change was made.
  const load = useCallback(
    async (change?: () => Promise<unknown>) => {
      let done = false;
      setBusy(true);
      try {
        try {
          await change?.();
          done = true;
        } finally {
          const [list, published, offered] = await Promise.all([hooks(api), definitions(api), hookChoices(api)]);
          if (current.current === api) {
            setViews(list.Items);
            setOwn(published);
            setChoices(offered);
          }
        }
      } catch (error) {
        if (current.current === api) report(error);
      } finally {
        if (current.current === api) setBusy(false);
      }
      return done;
    },
    [api],
  );
  useEffect(() => {
    current.current = api;
    setViews([]);
    setOwn([]);
    void load();
  }, [api, load]);
  const writes = api.holds('Configuration:Write');
  const names = new Set([...views.map((view) => view.Hook), ...own.map((hook) => hook.Id)]);
  const shown: Shown[] = [
    ...views.filter((view) => view.Plugin).map((view) => ({ view })),
    ...own.map((hook) => ({
      own: hook,
      view: { ...hook, Hook: hook.Id, Version: String(hook.Revision), Check: !!hook.Check },
    })),
  ];
  const offered = templates(t).filter((template) => !names.has(t(template.key)));
  const place = (id: string) => {
    const folder = folders.find((item) => item.Id === id);
    return folder ? folderName(folder) : id;
  };
  const blank = (event: HookEvent): HookDefinition => ({
    Id: '',
    Revision: 1,
    Enabled: true,
    Event: event,
    Script: { Language: 'Python', Source: 'import json, sys\n\nhook = json.load(sys.stdin)\n' },
    ReadsWorkspace: false,
    TimeoutSeconds: timeLimit(event),
  });
  const save = (hook: HookDefinition, saved?: HookDefinition) =>
    load(async () => {
      await saveHook(api, hook, saved);
      toast(t('hookSaved', { Name: hook.Id }));
    });
  async function erase(hook: HookDefinition) {
    if (!(await confirmAction(t('hookDeleteConfirm', { Name: hook.Id }), t('configDelete')))) return;
    void load(async () => {
      await deleteHook(api, hook);
      toast(t('hookDeleted', { Name: hook.Id }));
    });
  }
  // A Session event decides nothing, so its column is there only when a hook uses it.
  const sessionEvents = (['SessionStart', 'SessionPause', 'SessionResume', 'SessionClose'] as const).filter((event) =>
    shown.some((item) => item.view.Event === event),
  );
  const columns: { event: HookEvent; icon: IconName; does: readonly (typeof stages)[number]['does'][number][] }[] = [
    ...stages,
    ...sessionEvents.map((event) => ({ event, icon: 'clock' as const, does: [] })),
  ];
  return (
    <main className="hooks" aria-busy={busy}>
      <h1>{t('hookTitle')}</h1>
      <div className="hook-flow">
        {columns.map(({ event, icon, does }) => (
          <section key={event} aria-label={t(eventLabels[event])}>
            <div className="hook-line">
              <span className="hook-point" aria-hidden="true">
                <Icon name={icon} />
              </span>
            </div>
            <div className="hook-stage">
              <h2>{t(eventLabels[event])}</h2>
              <ul>
                {does.map((decision) => (
                  <li key={decision}>{t(decision)}</li>
                ))}
              </ul>
              {writes && (
                <button
                  type="button"
                  className="icon-button"
                  title={t('hookNew')}
                  aria-label={t('hookNew')}
                  onClick={() => setOpen({ hook: blank(event) })}
                >
                  <Icon name="plus" />
                </button>
              )}
            </div>
            {shown
              .filter((item) => item.view.Event === event)
              .map((item) => (
                <Card
                  key={item.view.Hook}
                  item={item}
                  t={t}
                  place={place}
                  writes={writes && !busy}
                  open={(hook) => setOpen({ hook, saved: hook })}
                  toggle={(hook) => void save({ ...hook, Enabled: !hook.Enabled }, hook)}
                  erase={(hook) => void erase(hook)}
                />
              ))}
            {writes &&
              offered
                .filter((template) => template.Event === event)
                .map(({ key, icon: mark, ...template }) => (
                  <button
                    key={key}
                    type="button"
                    className="rule-card"
                    onClick={() => setOpen({ hook: { Id: t(key), Revision: 1, Enabled: true, ...template } })}
                  >
                    <Icon name={mark} />
                    <span className="info-text">
                      <strong>{t(key)}</strong>
                      {template.Tools && <code>{template.Tools.join(' · ')}</code>}
                    </span>
                    <Icon name="plus" />
                  </button>
                ))}
          </section>
        ))}
      </div>
      {open && (
        <HookForm
          t={t}
          hook={open.hook}
          saved={!!open.saved}
          taken={names}
          places={[...new Set([...workspaces, ...folders.map((folder) => folder.Id)])]}
          decisions={choices.decisions}
          recipes={choices.recipes}
          place={place}
          close={() => setOpen(undefined)}
          save={(hook) => {
            // The form stays until the hook is saved.
            void save(hook, open.saved).then((done) => done && setOpen(undefined));
          }}
        />
      )}
    </main>
  );
}

function Card({
  item: { view, own },
  t,
  place,
  writes,
  open,
  toggle,
  erase,
}: {
  item: Shown;
  t: Translate;
  place: (id: string) => string;
  writes: boolean;
  open: (hook: HookDefinition) => void;
  toggle: (hook: HookDefinition) => void;
  erase: (hook: HookDefinition) => void;
}) {
  const name = <strong>{view.Hook}</strong>;
  const at = view.Workspaces?.map(place).join(' · ') ?? t('hookAllWorkspaces');
  return (
    <article className={own && !own.Enabled ? 'hook-card off' : 'hook-card'}>
      <div className="hook-top">
        {own ? (
          <button type="button" className="hook-name" onClick={() => open(own)}>
            {name}
          </button>
        ) : (
          name
        )}
        {own ? (
          <>
            <input
              type="checkbox"
              aria-label={t('hookEnabled')}
              title={t('hookEnabled')}
              checked={own.Enabled}
              disabled={!writes}
              onChange={() => toggle(own)}
            />
            {writes && (
              <EditorActions
                t={t}
                items={[
                  { label: t('hookEdit'), icon: 'write', select: () => open(own) },
                  { label: t('configDelete'), icon: 'trash', danger: true, select: () => erase(own) },
                ]}
              />
            )}
          </>
        ) : (
          <span className="tag">{view.Plugin}</span>
        )}
      </div>
      <div className="hook-facts">
        {(view.Event === 'PreToolUse' || view.Event === 'PostToolUse') && (
          <span title={t('hookTools')}>
            <Icon name="tune" />
            {view.Tools?.join(' · ') ?? t('hookAllTools')}
          </span>
        )}
        <span title={t('hookWorkspaces')}>
          <Icon name="folder" />
          {at}
        </span>
        {view.Recipes && (
          <span title={t('hookRecipes')}>
            <Icon name="person" />
            {view.Recipes.join(' · ')}
          </span>
        )}
        {(own?.Check ?? view.Check) && (
          <span title={t('hookCheck')}>
            <Icon name="shield" />
            {own?.Check ? t('hookRuleCount', { Count: own.Check.Rules.length }) : t('hookCheck')}
          </span>
        )}
        <span title={t('commandTimeout')}>
          <Icon name="clock" />
          {view.TimeoutSeconds}s
        </span>
      </div>
    </article>
  );
}
