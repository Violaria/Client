import { useState } from 'react';
import type { RunView, ToolDefinition } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { ToolPreviewView } from '../conversation/ToolEffect.tsx';
import { toolLabel } from '../conversation/tools.ts';
import { resolveRun } from './client.ts';

const outcomes = [
  ['Unknown', 'runResolveUnknown'],
  ['Applied', 'runResolveApplied'],
  ['NotApplied', 'runResolveNotApplied'],
] as const;

/** Asks what became of a Run's calls of unknown outcome, which keep its Session waiting. */
export function RunResolutionView({
  api,
  run,
  tools,
  t,
  report,
  resolved,
}: {
  api: Api;
  run: RunView;
  tools: readonly ToolDefinition[];
  t: Translate;
  report: (error: unknown) => void;
  resolved?: () => Promise<unknown>;
}) {
  const [busy, setBusy] = useState(false);
  return (
    <section className="approval tool-decision" aria-label={t('runResolve')}>
      <h3>{t('runResolve')}</h3>
      <p>{t('runResolveNote')}</p>
      {run.Unresolved?.map(({ Call: call, Preview: preview }) => (
        <div key={call.Id}>
          <strong>{toolLabel(tools, call.Name, t)}</strong>
          {preview ? <ToolPreviewView preview={preview} t={t} /> : <pre>{JSON.stringify(call.Arguments, null, 2)}</pre>}
        </div>
      ))}
      <div className="actions">
        {outcomes.map(([outcome, label]) => (
          <button
            key={outcome}
            className={outcome === 'Unknown' ? 'primary' : undefined}
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void resolveRun(api, run.Id, outcome)
                .then(resolved)
                .catch(report)
                .finally(() => setBusy(false));
            }}
          >
            {t(label)}
          </button>
        ))}
      </div>
    </section>
  );
}
