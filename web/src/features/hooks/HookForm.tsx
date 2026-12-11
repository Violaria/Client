import { useState } from 'react';
import type { HookDefinition, HookEvent } from '@armillary/protocol';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import type { Translate } from '../../l10n.ts';
import { FormDialog, Segments } from '../inspector/parts.tsx';
import { timeLimit, toolEvent } from './client.ts';
import { eventLabels } from './Hooks.tsx';

/** The tools a hook most often watches; any other is typed in. */
const common = ['Exec', 'Write', 'Edit', 'Read', 'WebFetch', 'StartJob', 'AgentStart', 'CallCapability'];

/** Chips of which none taken means all. */
function Choice({
  label,
  all,
  items,
  text,
  chosen,
  choose,
  children,
}: {
  label: string;
  all: string;
  items: string[];
  text: (item: string) => string;
  chosen: string[];
  choose: (chosen: string[]) => void;
  children?: React.ReactNode;
}) {
  return (
    <div className="hook-choice" role="group" aria-label={label}>
      <span>{label}</span>
      <div>
        <button type="button" aria-pressed={!chosen.length} onClick={() => choose([])}>
          {all}
        </button>
        {items.map((item) => (
          <button
            key={item}
            type="button"
            aria-pressed={chosen.includes(item)}
            onClick={() => choose(chosen.includes(item) ? chosen.filter((other) => other !== item) : [...chosen, item])}
          >
            {text(item)}
          </button>
        ))}
        {children}
      </div>
    </div>
  );
}

export function HookForm({
  t,
  hook,
  saved,
  taken,
  places,
  place,
  close,
  save,
}: {
  t: Translate;
  hook: HookDefinition;
  /** The hook is published, so it keeps its name. */
  saved: boolean;
  /** The names of other hooks. */
  taken: ReadonlySet<string>;
  places: string[];
  place: (id: string) => string;
  close: () => void;
  save: (hook: HookDefinition) => void;
}) {
  const [draft, setDraft] = useState(hook),
    [typed, setTyped] = useState('');
  const change = (part: Partial<HookDefinition>) => setDraft((was) => ({ ...was, ...part }));
  const limit = timeLimit(draft.Event);
  const tools = draft.Tools ?? [],
    chosen = draft.Workspaces ?? [];
  const id = draft.Id.trim();
  const clash = !saved && taken.has(id);
  const ready =
    !!id && !clash && !!draft.Script.Source.trim() && draft.TimeoutSeconds >= 1 && draft.TimeoutSeconds <= limit;
  const events: HookEvent[] = ['PreToolUse', 'PostToolUse', 'Stop'];
  if (!events.includes(hook.Event)) events.push(hook.Event);
  const addTool = () => {
    if (!typed) return;
    if (!tools.includes(typed)) change({ Tools: [...tools, typed] });
    setTyped('');
  };
  return (
    <FormDialog label={saved ? hook.Id : t('hookNew')} close={close} wide>
      <form
        className="hook-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready) return;
          const { Tools: _tools, Workspaces: _workspaces, ...rest } = draft;
          save({
            ...rest,
            Id: id,
            ...(toolEvent(draft.Event) && tools.length ? { Tools: tools } : {}),
            ...(chosen.length ? { Workspaces: chosen } : {}),
          });
        }}
      >
        {!saved && (
          <label>
            {t('columnName')}
            <input
              required
              maxLength={128}
              value={draft.Id}
              aria-invalid={clash}
              onChange={(event) => change({ Id: event.target.value })}
            />
            {clash && <small role="alert">{t('knowledgeNameTaken', { Name: id })}</small>}
          </label>
        )}
        <Segments
          label={t('hookEvent')}
          items={events.map((event) => [event, t(eventLabels[event])] as const)}
          value={draft.Event}
          choose={(event) => change({ Event: event, TimeoutSeconds: Math.min(draft.TimeoutSeconds, timeLimit(event)) })}
        />
        {toolEvent(draft.Event) && (
          <Choice
            label={t('hookTools')}
            all={t('hookAllTools')}
            items={[...new Set([...common, ...tools])]}
            text={(tool) => tool}
            chosen={tools}
            choose={(next) => change({ Tools: next })}
          >
            <input
              value={typed}
              spellCheck={false}
              placeholder={t('configAddItem')}
              aria-label={t('configAddItem')}
              onChange={(event) => setTyped(event.target.value.trim())}
              onBlur={addTool}
              onKeyDown={(event) => {
                if (event.key !== 'Enter') return;
                event.preventDefault();
                addTool();
              }}
            />
          </Choice>
        )}
        <Choice
          label={t('hookWorkspaces')}
          all={t('hookAllWorkspaces')}
          items={[...new Set([...places, ...chosen])]}
          text={place}
          chosen={chosen}
          choose={(next) => change({ Workspaces: next })}
        />
        <div className="hook-script">
          <div className="part-head">
            <h3>{t('hookScript')}</h3>
            <Segments
              label={t('hookScript')}
              items={
                [
                  ['Python', 'Python'],
                  ['Shell', 'Bash'],
                ] as const
              }
              value={draft.Script.Language}
              choose={(Language) => change({ Script: { ...draft.Script, Language } })}
            />
          </div>
          <CodeEditor
            t={t}
            label={t('hookScript')}
            rows={11}
            value={draft.Script.Source}
            onChange={(Source) => change({ Script: { ...draft.Script, Source } })}
          />
        </div>
        <div className="hook-limits">
          <label>
            <input
              type="checkbox"
              checked={draft.ReadsWorkspace}
              onChange={(event) => change({ ReadsWorkspace: event.target.checked })}
            />
            {t('hookReads')}
          </label>
          <div className="hook-time">
            <span>{t('commandTimeout')}</span>
            <input
              type="number"
              aria-label={t('commandTimeout')}
              min={1}
              max={limit}
              value={draft.TimeoutSeconds}
              onChange={(event) => change({ TimeoutSeconds: event.target.valueAsNumber || 0 })}
            />
          </div>
        </div>
        <div className="actions">
          <button className="primary" disabled={!ready}>
            {t('save')}
          </button>
        </div>
      </form>
    </FormDialog>
  );
}
