import { useState } from 'react';
import type { ContextCompactionReading, SessionSettings as Settings } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { toast } from '../../app/Toast.tsx';
import { compactionSources, parseWindow, tokenLabel } from './compactionWindow.ts';
import { useCompactionSettings } from './useCompactionSettings.ts';
import { SessionTuning } from './SessionTuning.tsx';

/** The Session's own settings, then the user's compaction settings for its model: saved on the Host, applied from the next Run. */
export function SessionSettings({
  api,
  session,
  settings: own,
  model,
  reading,
  t,
  report,
}: {
  api: Api;
  session: string;
  settings?: Settings;
  model: string;
  reading?: ContextCompactionReading;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const { settings, busy, save } = useCompactionSettings(api, report, () => toast(t('compactionSettingsSaved')));
  return (
    <section className="session-settings">
      {own && <SessionTuning api={api} session={session} model={model} settings={own} t={t} report={report} />}
      {settings && <UserCompaction settings={settings} busy={busy} save={save} model={model} reading={reading} t={t} />}
    </section>
  );
}

function UserCompaction({
  settings,
  busy,
  save,
  model,
  reading,
  t,
}: {
  settings: NonNullable<ReturnType<typeof useCompactionSettings>['settings']>;
  busy: boolean;
  save: ReturnType<typeof useCompactionSettings>['save'];
  model: string;
  reading?: ContextCompactionReading;
  t: Translate;
}) {
  return (
    <section className="settings-group">
      <h3>{t('settingsUserCompaction')}</h3>
      <WindowRow
        label={t('settingsModelWindow', { model })}
        value={settings.models[model]}
        busy={busy}
        t={t}
        save={(tokens) => void save({ models: { ...settings.models, [model]: tokens } })}
        reset={() => {
          const models = { ...settings.models };
          delete models[model];
          void save({ models });
        }}
      />
      <WindowRow
        label={t('settingsGlobalWindow')}
        value={settings.autoCompactWindow}
        busy={busy}
        t={t}
        save={(tokens) => void save({ autoCompactWindow: tokens })}
        reset={() => void save({ autoCompactWindow: undefined })}
      />
      <label className="settings-row">
        <span>{t('settingsIdleCompaction')}</span>
        <input
          type="checkbox"
          checked={settings.idleCompaction}
          disabled={busy}
          onChange={(event) => void save({ idleCompaction: event.target.checked })}
        />
      </label>
      {reading && (
        <p className="settings-reading">
          {t('contextCompaction', {
            window: tokenLabel(reading.windowTokens),
            source: t(compactionSources[reading.source]),
            trigger: tokenLabel(reading.triggerTokens),
          })}
        </p>
      )}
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
  const [draft, setDraft] = useState('');
  function submit() {
    const tokens = parseWindow(draft);
    if (tokens === undefined) {
      toast(t('autocompactInvalid', { value: draft }), 'bad');
      return;
    }
    setDraft('');
    save(tokens);
  }
  return (
    <div className="settings-row">
      <span>{label}</span>
      <strong>{value === undefined ? t('compactionSourceAuto') : tokenLabel(value)}</strong>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <input
          value={draft}
          placeholder="600k"
          aria-label={label}
          disabled={busy}
          onChange={(event) => setDraft(event.target.value)}
        />
        <button type="submit" disabled={busy || !draft.trim()}>
          {t('save')}
        </button>
        {value !== undefined && (
          <button type="button" disabled={busy} onClick={reset}>
            {t('settingsWindowAuto')}
          </button>
        )}
      </form>
    </div>
  );
}
