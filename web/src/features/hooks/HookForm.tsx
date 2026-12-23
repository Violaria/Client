import { useState } from 'react';
import type { HookCheck, HookDefinition, HookEvent } from '@armillary/protocol';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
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
  decisions,
  recipes,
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
  /** The `Text.Decide` bindings a check may ask. */
  decisions: string[];
  /** The Recipes and branches a hook may be limited to. */
  recipes: string[];
  close: () => void;
  save: (hook: HookDefinition) => void;
}) {
  const [draft, setDraft] = useState(hook),
    [typed, setTyped] = useState('');
  // The script and the check the form holds, so switching between them loses neither.
  const [script, setScript] = useState(
      hook.Script ?? { Language: 'Python' as const, Source: 'import json, sys\n\nhook = json.load(sys.stdin)\n' },
    ),
    [check, setCheck] = useState<HookCheck>(
      hook.Check ?? { Binding: decisions[0] ?? '', Rules: [{ Name: 'Rule1', Text: '' }], Decision: 'Deny' },
    ),
    [judged, setJudged] = useState(!!hook.Check);
  const change = (part: Partial<HookDefinition>) => setDraft((was) => ({ ...was, ...part }));
  const checking = judged && draft.Event === 'PreToolUse';
  const limit = timeLimit(draft.Event, checking);
  const tools = draft.Tools ?? [],
    chosen = draft.Workspaces ?? [],
    limited = draft.Recipes ?? [];
  const id = draft.Id.trim();
  const clash = !saved && taken.has(id);
  const names = check.Rules.map((rule) => rule.Name.trim());
  const rulesReady =
    !!check.Binding &&
    check.Rules.every((rule) => /^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(rule.Name.trim()) && rule.Text.trim()) &&
    new Set(names).size === names.length;
  const ready =
    !!id &&
    !clash &&
    (checking ? rulesReady : !!script.Source.trim()) &&
    draft.TimeoutSeconds >= 1 &&
    draft.TimeoutSeconds <= limit;
  const setRule = (index: number, part: Partial<HookCheck['Rules'][number]>) =>
    setCheck((was) => ({ ...was, Rules: was.Rules.map((rule, at) => (at === index ? { ...rule, ...part } : rule)) }));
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
          const {
            Tools: _tools,
            Workspaces: _workspaces,
            Recipes: _recipes,
            Recent: _recent,
            Script: _script,
            Check: _check,
            ...rest
          } = draft;
          save({
            ...rest,
            Id: id,
            ...(toolEvent(draft.Event) && tools.length ? { Tools: tools } : {}),
            ...(chosen.length ? { Workspaces: chosen } : {}),
            ...(limited.length ? { Recipes: limited } : {}),
            ...(toolEvent(draft.Event) && draft.Recent ? { Recent: draft.Recent } : {}),
            ...(checking
              ? {
                  Check: {
                    ...check,
                    Rules: check.Rules.map((rule) => ({ Name: rule.Name.trim(), Text: rule.Text.trim() })),
                  },
                }
              : { Script: script }),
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
        {!!recipes.length && (
          <Choice
            label={t('hookRecipes')}
            all={t('hookAllRecipes')}
            items={[...new Set([...recipes, ...limited])]}
            text={(recipe) => recipe}
            chosen={limited}
            choose={(next) => change({ Recipes: next })}
          />
        )}
        {draft.Event === 'PreToolUse' && (
          <Segments
            label={t('hookJudge')}
            items={[
              ['Script', t('hookScript')],
              ['Check', t('hookCheck')],
            ]}
            value={checking ? 'Check' : 'Script'}
            choose={(kind) => {
              setJudged(kind === 'Check');
              change({ TimeoutSeconds: Math.min(draft.TimeoutSeconds, timeLimit(draft.Event, kind === 'Check')) });
            }}
          />
        )}
        {checking ? (
          <div className="hook-check">
            <div className="hook-check-head">
              <label>
                {t('hookDecider')}
                <Select
                  aria-label={t('hookDecider')}
                  value={check.Binding}
                  onChange={(event) => setCheck((was) => ({ ...was, Binding: event.target.value }))}
                >
                  {[...new Set([...decisions, check.Binding])].filter(Boolean).map((binding) => (
                    <option key={binding} value={binding}>
                      {binding}
                    </option>
                  ))}
                </Select>
              </label>
              <label>
                {t('hookThreshold')}
                <input
                  type="number"
                  min={0.05}
                  max={0.95}
                  step={0.05}
                  value={check.Threshold ?? 0.5}
                  onChange={(event) => setCheck((was) => ({ ...was, Threshold: event.target.valueAsNumber || 0.5 }))}
                />
              </label>
              <Segments
                label={t('hookOnBreach')}
                items={[
                  ['Deny', t('hookBreachDeny')],
                  ['Ask', t('hookBreachAsk')],
                ]}
                value={check.Decision}
                choose={(Decision) => setCheck((was) => ({ ...was, Decision }))}
              />
            </div>
            <ol className="hook-rules">
              {check.Rules.map((rule, index) => (
                <li key={index}>
                  <input
                    aria-label={t('hookRuleName')}
                    placeholder={t('hookRuleName')}
                    spellCheck={false}
                    maxLength={64}
                    value={rule.Name}
                    onChange={(event) => setRule(index, { Name: event.target.value })}
                  />
                  <textarea
                    aria-label={t('hookRuleText')}
                    placeholder={t('hookRuleText')}
                    rows={2}
                    maxLength={1024}
                    value={rule.Text}
                    onChange={(event) => setRule(index, { Text: event.target.value })}
                  />
                  <button
                    type="button"
                    className="icon-button"
                    title={t('configDelete')}
                    aria-label={t('configDelete')}
                    disabled={check.Rules.length === 1}
                    onClick={() => setCheck((was) => ({ ...was, Rules: was.Rules.filter((_, at) => at !== index) }))}
                  >
                    <Icon name="trash" />
                  </button>
                </li>
              ))}
            </ol>
            {check.Rules.length < 16 && (
              <button
                type="button"
                className="quiet hook-rule-add"
                onClick={() =>
                  setCheck((was) => ({
                    ...was,
                    Rules: [...was.Rules, { Name: `Rule${was.Rules.length + 1}`, Text: '' }],
                  }))
                }
              >
                <Icon name="plus" />
                {t('hookRuleAdd')}
              </button>
            )}
          </div>
        ) : (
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
                value={script.Language}
                choose={(Language) => setScript((was) => ({ ...was, Language }))}
              />
            </div>
            <CodeEditor
              t={t}
              label={t('hookScript')}
              rows={11}
              value={script.Source}
              onChange={(Source) => setScript((was) => ({ ...was, Source }))}
            />
          </div>
        )}
        <div className="hook-limits">
          {toolEvent(draft.Event) && (
            <div className="hook-time">
              <span>{t('hookRecent')}</span>
              <input
                type="number"
                aria-label={t('hookRecent')}
                min={0}
                max={8}
                value={draft.Recent ?? 0}
                onChange={(event) => change({ Recent: Math.max(0, Math.min(8, event.target.valueAsNumber || 0)) })}
              />
            </div>
          )}
          {!checking && (
            <label>
              <input
                type="checkbox"
                checked={draft.ReadsWorkspace}
                onChange={(event) => change({ ReadsWorkspace: event.target.checked })}
              />
              {t('hookReads')}
            </label>
          )}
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
