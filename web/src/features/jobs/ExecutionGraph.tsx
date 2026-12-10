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
  const selected = definition.nodes.some((n) => n.id === node) ? node : (definition.nodes[0]?.id ?? '');
  const path = (id: string) => (scope ? scope + '/' + id : id);
  const records = steps.get(path(selected)) ?? [];
  const attempts = job.workflowSteps ?? [];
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
                {prefix || '/'} · {flow.id}@{flow.revision}
              </option>
            ))}
          </Select>
        </label>
      )}
      <p>
        <code>
          {definition.id}@{definition.revision}
        </code>
      </p>
      <WorkflowBoard
        nodes={definition.nodes.map((n) => ({ ...n }))}
        layout={{}}
        selected={selected}
        select={setNode}
        caption={(id) => {
          const last = steps.get(path(id))?.at(-1);
          return last ? stateText(t, last.state) : t('workflowEvidenceMissing');
        }}
      />
      <p>
        <code>{path(selected)}</code>
      </p>
      {!records.length && <p>{t('workflowEvidenceMissing')}</p>}
      {records.map((step) => {
        const overlaps = overlapping(step, attempts);
        return (
          <div key={step.attempt}>
            <button type="button" onClick={() => show(path(selected), step.attempt)}>
              {t('workflowAttempt')} {step.attempt} · {stateText(t, step.state)}
            </button>
            {overlaps.length > 0 && (
              <p>
                {t('workflowOverlap')} · {overlaps.map((s) => (s.stepPath ?? s.nodeId) + ' #' + s.attempt).join(', ')}
              </p>
            )}
          </div>
        );
      })}
    </section>
  );
}
