import { useEffect, useId, useState } from 'react';
import type { ModelControlContract, SessionSettings, SessionSettingsUpdate } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { publishSessionSettings, readSessionSettings } from './sessionTuning.ts';
import { toast } from '../../app/Toast.tsx';
import { Menu } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Segments } from '../inspector/parts.tsx';

type Value = SessionSettings['Controls'][string];
type Controls = Record<string, ModelControlContract>;

/** The standard controls in display order, with their translated names. */
export const standardControls = {
  temperature: 'controlTemperature',
  topP: 'controlTopP',
  topK: 'controlTopK',
  minP: 'controlMinP',
  maxOutputTokens: 'controlMaxOutputTokens',
  reasoningEffort: 'controlReasoningEffort',
  seed: 'controlSeed',
  stop: 'controlStop',
  presencePenalty: 'controlPresencePenalty',
  frequencyPenalty: 'controlFrequencyPenalty',
  repetitionPenalty: 'controlRepetitionPenalty',
} as const;
type ControlKey = (typeof standardControls)[keyof typeof standardControls];
const INSTRUCTIONS_CHARACTERS = 16000;

function controlName(name: string, t: Translate): string {
  const key = (standardControls as Record<string, ControlKey | undefined>)[name];
  return key ? t(key) : name;
}
function order(names: string[]): string[] {
  const standard = Object.keys(standardControls);
  const rank = (name: string) => (standard.includes(name) ? standard.indexOf(name) : standard.length);
  return [...names].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}
/** The offered controls of a Session, read once per Session and model. */
function useOffered(api: Api, session: string, model: string, report: (error: unknown) => void) {
  const [controls, setControls] = useState<Controls>();
  useEffect(() => {
    let alive = true;
    void readSessionSettings(api, session)
      .then((value) => {
        if (alive) setControls(value.Controls);
      })
      .catch((error) => {
        if (alive) report(error);
      });
    return () => {
      alive = false;
    };
  }, [api, session, model, report]);
  return controls;
}

/** A Session's own settings: model parameters, instructions and idle compaction. Changes apply from the next Run. */
export function SessionTuning({
  api,
  session,
  model,
  settings,
  t,
  report,
}: {
  api: Api;
  session: string;
  model: string;
  settings: SessionSettings;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const controls = useOffered(api, session, model, report);
  const [busy, setBusy] = useState(false);
  const [drafts, setDrafts] = useState<string[]>([]);
  async function save(change: Partial<SessionSettingsUpdate>) {
    const update: SessionSettingsUpdate = {
      ExpectedRevision: settings.Revision,
      Controls: settings.Controls,
      InstructionsMode: settings.InstructionsMode,
      ...(settings.Instructions !== undefined ? { Instructions: settings.Instructions } : {}),
      ...(settings.IdleCompaction !== undefined ? { IdleCompaction: settings.IdleCompaction } : {}),
      ...change,
    };
    for (const key of ['Instructions', 'IdleCompaction'] as const)
      if (key in change && change[key] === undefined) delete update[key];
    setBusy(true);
    try {
      await publishSessionSettings(api, session, update);
      toast(t('sessionSettingsSaved'));
      return true;
    } catch (error) {
      report(error);
      return false;
    } finally {
      setBusy(false);
    }
  }
  function setControl(name: string, value: Value | undefined) {
    const next = { ...settings.Controls };
    if (value === undefined) delete next[name];
    else next[name] = value;
    setDrafts((drafts) => drafts.filter((draft) => draft !== name));
    return save({ Controls: next });
  }
  if (!controls) return null;
  const set = order(Object.keys(settings.Controls).filter((name) => controls[name] || drafts.includes(name)));
  const shown = [...set, ...order(drafts.filter((name) => !set.includes(name)))];
  const unset = order(Object.keys(controls).filter((name) => !shown.includes(name)));
  const tuned = Object.keys(settings.Controls).length;
  return (
    <>
      <section className="settings-group" aria-labelledby={`${session}-controls`}>
        <div className="part-head">
          <h3 id={`${session}-controls`}>{t('settingsModelControls')}</h3>
          <Menu
            icon="plus"
            label={t('inspectAdd')}
            disabled={busy}
            content={
              <>
                {unset.map((name) => (
                  <button key={name} onClick={() => setDrafts((drafts) => [...drafts, name])}>
                    {controlName(name, t)}
                  </button>
                ))}
                {tuned > 0 && (
                  <>
                    <hr />
                    <button onClick={() => void save({ Controls: {} })}>{t('settingsControlsReset')}</button>
                  </>
                )}
              </>
            }
          />
        </div>
        <div className="info-rows">
          {shown.map((name) => (
            <ControlRow
              key={name}
              name={name}
              control={controls[name]}
              value={settings.Controls[name]}
              busy={busy}
              t={t}
              save={(value) => setControl(name, value)}
              reset={() =>
                Object.hasOwn(settings.Controls, name)
                  ? void setControl(name, undefined)
                  : setDrafts((drafts) => drafts.filter((draft) => draft !== name))
              }
            />
          ))}
        </div>
      </section>
      <Instructions settings={settings} busy={busy} t={t} save={save} />
      <section className="settings-group">
        <h3>{t('settingsSessionIdle')}</h3>
        <Segments
          label={t('settingsSessionIdle')}
          items={[
            ['follow', t('settingsControlDefault')],
            ['on', t('settingsIdleOn')],
            ['off', t('settingsIdleOff')],
          ]}
          value={settings.IdleCompaction === undefined ? 'follow' : settings.IdleCompaction ? 'on' : 'off'}
          choose={(choice) => void save({ IdleCompaction: choice === 'follow' ? undefined : choice === 'on' })}
        />
      </section>
    </>
  );
}

function ControlRow({
  name,
  control,
  value,
  busy,
  t,
  save,
  reset,
}: {
  name: string;
  control: ModelControlContract | undefined;
  value: Value | undefined;
  busy: boolean;
  t: Translate;
  save: (value: Value) => Promise<boolean>;
  reset: () => void;
}) {
  const id = useId();
  const label = controlName(name, t);
  const notes = [
    control?.Minimum !== undefined && control.Maximum !== undefined
      ? t('settingsControlRange', { Minimum: String(control.Minimum), Maximum: String(control.Maximum) })
      : undefined,
    control?.Candidates ? t('settingsControlCandidates', { Models: control.Candidates.join(', ') }) : undefined,
  ].filter(Boolean);
  return (
    <div className="settings-row control-row" data-control={name}>
      <label htmlFor={id}>
        {label}
        {control?.Native && <code>{control.Native}</code>}
      </label>
      <button
        type="button"
        className="property-remove"
        title={t('settingsControlRemove', { Name: label })}
        aria-label={t('settingsControlRemove', { Name: label })}
        disabled={busy}
        onClick={reset}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
        </svg>
      </button>
      <div className="control-editor">
        {control ? (
          <Editor id={id} control={control} value={value} busy={busy} label={label} t={t} save={save} />
        ) : (
          <span className="muted">{String(value)}</span>
        )}
        {notes.length > 0 && <small className="muted">{notes.join(' · ')}</small>}
      </div>
    </div>
  );
}

function Editor({
  id,
  control,
  value,
  busy,
  label,
  t,
  save,
}: {
  id: string;
  control: ModelControlContract;
  value: Value | undefined;
  busy: boolean;
  label: string;
  t: Translate;
  save: (value: Value) => Promise<boolean>;
}) {
  const [text, setText] = useState(typeof value === 'number' ? String(value) : '');
  const [item, setItem] = useState('');
  useEffect(() => setText(typeof value === 'number' ? String(value) : ''), [value]);
  if (control.Kind === 'Enum')
    return (
      <Select
        aria-label={label}
        value={typeof value === 'string' ? value : ''}
        disabled={busy}
        onChange={(event) => void save(event.target.value)}
      >
        {value === undefined && (
          <option value="" disabled>
            —
          </option>
        )}
        {(control.Values ?? []).map((choice) => (
          <option key={choice} value={choice}>
            {choice}
          </option>
        ))}
      </Select>
    );
  if (control.Kind === 'Boolean')
    return (
      <input
        id={id}
        type="checkbox"
        checked={value === true}
        disabled={busy}
        onChange={(event) => void save(event.target.checked)}
      />
    );
  if (control.Kind === 'List') {
    const items = Array.isArray(value) ? value : [];
    const full = items.length >= (control.MaxItems ?? 16);
    const add = () => {
      if (!item || items.includes(item) || full) return;
      void save([...items, item]).then((saved) => saved && setItem(''));
    };
    return (
      <ul className="chips">
        {items.map((entry, index) => (
          <li key={entry + index} className="chip">
            <span>{JSON.stringify(entry).slice(1, -1)}</span>
            <button
              type="button"
              disabled={busy}
              aria-label={`${t('configItemRemove', { Number: String(index + 1) })} · ${entry}`}
              onClick={() => void save(items.filter((_, other) => other !== index))}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          </li>
        ))}
        <li className="chip-input">
          <input
            id={id}
            value={item}
            disabled={busy || full}
            placeholder={t('configAddItem')}
            onChange={(event) => setItem(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault();
                add();
              }
            }}
          />
        </li>
      </ul>
    );
  }
  const integer = control.Kind === 'Integer';
  function submit() {
    const number = Number(text);
    const valid =
      text.trim() !== '' &&
      Number.isFinite(number) &&
      (!integer || Number.isInteger(number)) &&
      (control.Minimum === undefined || number >= control.Minimum) &&
      (control.Maximum === undefined || number <= control.Maximum);
    if (!valid) {
      toast(t('settingsControlInvalid', { Name: label, Value: text }), 'bad');
      return;
    }
    if (number !== value) void save(number);
  }
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <input
        id={id}
        inputMode={integer ? 'numeric' : 'decimal'}
        value={text}
        disabled={busy}
        onChange={(event) => setText(event.target.value)}
        onBlur={() => text.trim() && submit()}
      />
    </form>
  );
}

function Instructions({
  settings,
  busy,
  t,
  save,
}: {
  settings: SessionSettings;
  busy: boolean;
  t: Translate;
  save: (change: Partial<SessionSettingsUpdate>) => Promise<boolean>;
}) {
  const id = useId();
  const [text, setText] = useState(settings.Instructions ?? '');
  useEffect(() => setText(settings.Instructions ?? ''), [settings.Instructions]);
  const changed = text.trim() !== (settings.Instructions ?? '');
  const length = [...text].length;
  return (
    <section className="settings-group instructions" aria-labelledby={id}>
      <h3 id={id}>{t('settingsInstructions')}</h3>
      <textarea
        aria-labelledby={id}
        rows={4}
        value={text}
        disabled={busy}
        aria-invalid={length > INSTRUCTIONS_CHARACTERS}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="instructions-actions">
        <Segments
          label={t('settingsInstructionsMode')}
          items={[
            ['Append', t('inspectAppend')],
            ['Replace', t('inspectReplace')],
          ]}
          value={settings.InstructionsMode}
          choose={(mode) => void save({ InstructionsMode: mode })}
        />
        {length > INSTRUCTIONS_CHARACTERS && (
          <small className="info-error">
            {t('settingsInstructionsCount', { Count: length, Maximum: String(INSTRUCTIONS_CHARACTERS) })}
          </small>
        )}
        {changed && (
          <button
            type="button"
            className="primary"
            disabled={busy || length > INSTRUCTIONS_CHARACTERS}
            onClick={() => void save({ Instructions: text.trim() || undefined })}
          >
            {t('save')}
          </button>
        )}
      </div>
    </section>
  );
}
