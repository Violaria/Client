import type { JobView, WorkflowStepRun, WorkflowDefinition } from '@armillary/protocol';
import { object } from '../configuration/editor.ts';
import { validate } from '../../protocol.ts';

function definition(value: unknown): WorkflowDefinition | undefined {
  try {
    validate('WorkflowDefinition', value);
    return value as WorkflowDefinition;
  } catch {
    return;
  }
}

export function executionGraph(job: JobView) {
  const prepared = job.preview.job.prepared;
  const groups = new Map<string, WorkflowDefinition>();
  const steps = new Map<string, WorkflowStepRun[]>();
  for (const step of job.workflowSteps ?? []) {
    const path = step.stepPath ?? step.nodeId;
    const rows = steps.get(path) ?? [];
    rows.push(step);
    steps.set(path, rows);
  }
  if (!object(prepared)) return { groups, steps };
  const root = definition(prepared.definition);
  const composition = prepared.composition;
  const bindings = object(composition) && object(composition.definitions) ? composition.definitions : {};
  if (root) groups.set('', root);
  // Only recorded child invocations have a place on the actual execution graph.
  for (const path of steps.keys()) {
    const parts = path.split('/');
    let flow = root,
      index = 0;
    while (flow && index < parts.length - 1) {
      const parent = flow.nodes.find((n) => n.id === parts[index]);
      if (!parent || !object(parent.config) || typeof parent.config.workflow !== 'string') break;
      index++;
      if (parent.kind === 'foreach' && /^\d+$/.test(parts[index] ?? '')) index++;
      else if (parent.kind === 'loop' && parts[index] === 'iterations' && /^\d+$/.test(parts[index + 1] ?? ''))
        index += 2;
      else if (parent.kind !== 'subflow') break;
      const prefix = parts.slice(0, index).join('/');
      flow = groups.get(prefix) ?? definition(bindings[parent.config.workflow]);
      if (flow && index < parts.length) groups.set(prefix, flow);
    }
  }
  for (const rows of steps.values()) rows.sort((a, b) => a.attempt - b.attempt);
  return { groups, steps };
}

/** Compare recorded attempt intervals. A wait or skipped step is not evidence of parallel work. */
export function overlapping(step: WorkflowStepRun, rows: WorkflowStepRun[]) {
  function interval(row: WorkflowStepRun) {
    if (['skipped', 'waiting'].includes(row.state)) return;
    const start = Date.parse(row.startedAt),
      end = row.state === 'running' ? Infinity : Date.parse(row.updatedAt);
    if (Number.isFinite(start) && end > start) return [start, end] as const;
  }
  const span = interval(step);
  if (!span) return [];
  const path = step.stepPath ?? step.nodeId;
  return rows.filter((other) => {
    const otherPath = other.stepPath ?? other.nodeId;
    if (path === otherPath || path.startsWith(otherPath + '/') || otherPath.startsWith(path + '/')) return false;
    const period = interval(other);
    return period && Math.max(span[0], period[0]) < Math.min(span[1], period[1]);
  });
}
