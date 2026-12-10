import { useState } from 'react';
import type { RunView, ToolDefinition } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { ToolPreviewView } from '../conversation/ToolEffect.tsx';
import { toolLabel } from '../conversation/tools.ts';
import { resolveRun } from './client.ts';

const outcomes = [
  ['unknown', 'runResolveUnknown'],
  ['applied', 'runResolveApplied'],
  ['notApplied', 'runResolveNotApplied'],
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
      {run.unresolved?.map(({ call, preview }) => (
        <div key={call.id}>
          <strong>{toolLabel(tools, call.name, t)}</strong>
          {preview ? <ToolPreviewView preview={preview} t={t} /> : <pre>{JSON.stringify(call.arguments, null, 2)}</pre>}
        </div>
      ))}
      <div className="actions">
        {outcomes.map(([outcome, label]) => (
          <button
            key={outcome}
            className={outcome === 'unknown' ? 'primary' : undefined}
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void resolveRun(api, run.id, outcome)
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
