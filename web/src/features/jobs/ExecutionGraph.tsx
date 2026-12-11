import { useMemo, useState } from 'react';
import type { JobView } from '@armillary/protocol';
import { type Translate, stateText } from '../../l10n.ts';
import { WorkflowBoard } from '../configuration/WorkflowBoard.tsx';
import { executionGraph, overlapping } from './executionGraph.ts';
import { Select } from '../../app/Select.tsx';

export function ExecutionGraph({
  job,
  t,
  show,
}: {
  job: JobView;
  t: Translate;
  show: (path: string, attempt: number) => void;
}) {
  const { groups, steps } = useMemo(() => executionGraph(job), [job]);
  const [scope, setScope] = useState(''),
    [node, setNode] = useState('');
  const definition = groups.get(scope) ?? groups.get('');
  if (!definition) return <p>{t('workflowEvidenceMissing')}</p>;
  const selected = definition.Nodes.some((n) => n.Id === node) ? node : (definition.Nodes[0]?.Id ?? '');
  const path = (id: string) => (scope ? scope + '/' + id : id);
  const records = steps.get(path(selected)) ?? [];
  const attempts = job.WorkflowSteps ?? [];
  return (
    <section aria-label={t('workflowExecutionGraph')}>
      <h4>{t('workflowExecutionGraph')}</h4>
      {groups.size > 1 && (
        <label>
          {t('workflowInvocation')}{' '}
          <Select
            value={scope}
            onChange={(e) => {
              setScope(e.target.value);
              setNode('');
            }}
          >
            {[...groups].map(([prefix, flow]) => (
              <option key={prefix} value={prefix}>
                {prefix || '/'} · {flow.Id}@{flow.Revision}
              </option>
            ))}
          </Select>
        </label>
      )}
      <p>
        <code>
          {definition.Id}@{definition.Revision}
        </code>
      </p>
      <WorkflowBoard
        nodes={definition.Nodes.map((n) => ({ ...n }))}
        layout={{}}
        selected={selected}
        select={setNode}
        caption={(id) => {
          const last = steps.get(path(id))?.at(-1);
          return last ? stateText(t, last.State) : t('workflowEvidenceMissing');
        }}
      />
      <p>
        <code>{path(selected)}</code>
      </p>
      {!records.length && <p>{t('workflowEvidenceMissing')}</p>}
      {records.map((step) => {
        const overlaps = overlapping(step, attempts);
        return (
          <div key={step.Attempt}>
            <button type="button" onClick={() => show(path(selected), step.Attempt)}>
              {t('workflowAttempt')} {step.Attempt} · {stateText(t, step.State)}
            </button>
            {overlaps.length > 0 && (
              <p>
                {t('workflowOverlap')} · {overlaps.map((s) => (s.StepPath ?? s.NodeId) + ' #' + s.Attempt).join(', ')}
              </p>
            )}
          </div>
        );
      })}
    </section>
  );
}
