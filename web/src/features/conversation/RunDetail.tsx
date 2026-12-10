import { useEffect, useState } from 'react';
import type { RunView, SessionSnapshot } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { frozenVersion } from '../agents/frozenComposition.ts';
import { readRunSnapshot } from './snapshotClient.ts';
import { Select } from '../../app/Select.tsx';

export function RunDetail({
  api,
  run,
  runs,
  select,
  t,
  report,
}: {
  api: Api;
  run: RunView;
  runs: RunView[];
  select: (run: RunView) => void;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const [config, setConfig] = useState<SessionSnapshot | null>();
  useEffect(() => {
    let current = true;
    void readRunSnapshot(api, run.id).then(
      (value) => {
        if (current) setConfig(value);
      },
      (error) => {
        if (current) {
          setConfig(null);
          report(error);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [api, run.id, report]);
  return (
    <>
      <label>
        {t('runId')}
        <Select
          value={run.id}
          onChange={(event) => {
            const entry = runs.find((item) => item.id === event.target.value);
            if (entry) select(entry);
          }}
        >
          {runs.map((item) => (
            <option key={item.id} value={item.id}>
              {item.id}
            </option>
          ))}
        </Select>
      </label>
      <dl className="run-facts">
        <dt>{t('status')}</dt>
        <dd>{stateText(t, run.state)}</dd>
        <dt>{t('columnCreated')}</dt>
        <dd>{formatDate(run.createdAt)}</dd>
        {config && (
          <>
            <dt>{t('recipe')}</dt>
            <dd>{frozenVersion(config.recipe)}</dd>
            <dt>{t('binding')}</dt>
            <dd>
              {frozenVersion(config.binding)} · {config.binding.providerModel}
            </dd>
          </>
        )}
      </dl>
      {!config && <p role="status">{t(config === null ? 'snapshotUnavailable' : 'loading')}</p>}
      {run.error && (
        <p role="alert">
          {run.error.code} · {run.error.message}
        </p>
      )}
    </>
  );
}
