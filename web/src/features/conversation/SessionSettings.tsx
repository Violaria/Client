import { useState } from 'react';
import type { SessionSettings as Settings } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { toast } from '../../app/Toast.tsx';
import { parseWindow, tokenLabel } from './compactionWindow.ts';
import { useCompactionSettings } from './useCompactionSettings.ts';
import { SessionTuning } from './SessionTuning.tsx';

/** The Session's own settings, then the user's compaction settings for its model: saved on the Host, applied from the next Run. */
export function SessionSettings({
  api,
  session,
  settings: own,
  model,
  t,
  report,
}: {
  api: Api;
  session: string;
  settings?: Settings;
  model: string;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const { settings, busy, save } = useCompactionSettings(api, report, () => toast(t('compactionSettingsSaved')));
  return (
    <section className="session-settings">
      {own && <SessionTuning api={api} session={session} model={model} settings={own} t={t} report={report} />}
      {settings && <UserCompaction settings={settings} busy={busy} save={save} model={model} t={t} />}
    </section>
  );
}

function UserCompaction({
  settings,
  busy,
  save,
  model,
  t,
}: {
  settings: NonNullable<ReturnType<typeof useCompactionSettings>['settings']>;
  busy: boolean;
  save: ReturnType<typeof useCompactionSettings>['save'];
  model: string;
  t: Translate;
}) {
  return (
    <section className="settings-group">
      <h3>{t('inspectAllSessions')}</h3>
      <div className="info-rows">
        <WindowRow
          label={t('inspectCompactModel', { Model: model })}
          value={settings.Models[model]}
          busy={busy}
          t={t}
          save={(tokens) => void save({ Models: { ...settings.Models, [model]: tokens } })}
          reset={() => {
            const models = { ...settings.Models };
            delete models[model];
            void save({ Models: models });
          }}
        />
        <WindowRow
          label={t('automaticCompact')}
          value={settings.AutoCompactWindow}
          busy={busy}
          t={t}
          save={(tokens) => void save({ AutoCompactWindow: tokens })}
          reset={() => void save({ AutoCompactWindow: undefined })}
        />
        <label className="settings-row">
          <span title={t('settingsIdleCompaction')}>{t('inspectIdle')}</span>
          <input
            type="checkbox"
            checked={settings.IdleCompaction}
            disabled={busy}
            onChange={(event) => void save({ IdleCompaction: event.target.checked })}
          />
        </label>
      </div>
    </section>
  );
}

function WindowRow({
  label,
  value,
  busy,
  t,
  save,
  reset,
}: {
  label: string;
  value: number | undefined;
  busy: boolean;
  t: Translate;
  save: (tokens: number) => void;
  reset: () => void;
}) {
  const shown = value === undefined ? '' : tokenLabel(value);
  const [draft, setDraft] = useState<string>();
  /** Saves what was typed; an emptied field returns the window to automatic. */
  function submit() {
    const text = draft?.trim();
    if (text === undefined || text === shown) return;
    const tokens = parseWindow(text);
    if (text && tokens === undefined) {
      toast(t('autocompactInvalid', { Value: text }), 'bad');
      return;
    }
    setDraft(undefined);
    if (tokens === undefined) reset();
    else save(tokens);
  }
  return (
    <form
      className="settings-row"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <span>{label}</span>
      <input
        value={draft ?? shown}
        placeholder={t('compactionSourceAuto')}
        aria-label={label}
        disabled={busy}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={submit}
      />
    </form>
  );
}
