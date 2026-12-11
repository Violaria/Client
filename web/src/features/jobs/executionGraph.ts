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
  const prepared = job.Preview.Job.Prepared;
  const groups = new Map<string, WorkflowDefinition>();
  const steps = new Map<string, WorkflowStepRun[]>();
  for (const step of job.WorkflowSteps ?? []) {
    const path = step.StepPath ?? step.NodeId;
    const rows = steps.get(path) ?? [];
    rows.push(step);
    steps.set(path, rows);
  }
  if (!object(prepared)) return { groups, steps };
  const root = definition(prepared.Definition);
  const composition = prepared.Composition;
  const bindings = object(composition) && object(composition.Definitions) ? composition.Definitions : {};
  if (root) groups.set('', root);
  // Only recorded child invocations have a place on the actual execution graph.
  for (const path of steps.keys()) {
    const parts = path.split('/');
    let flow = root,
      index = 0;
    while (flow && index < parts.length - 1) {
      const parent = flow.Nodes.find((n) => n.Id === parts[index]);
      if (!parent || !object(parent.Config) || typeof parent.Config.Workflow !== 'string') break;
      index++;
      if (parent.Kind === 'Foreach' && /^\d+$/.test(parts[index] ?? '')) index++;
      else if (parent.Kind === 'Loop' && parts[index] === 'Iterations' && /^\d+$/.test(parts[index + 1] ?? ''))
        index += 2;
      else if (parent.Kind !== 'Subflow') break;
      const prefix = parts.slice(0, index).join('/');
      flow = groups.get(prefix) ?? definition(bindings[parent.Config.Workflow]);
      if (flow && index < parts.length) groups.set(prefix, flow);
    }
  }
  for (const rows of steps.values()) rows.sort((a, b) => a.Attempt - b.Attempt);
  return { groups, steps };
}

/** Compare recorded attempt intervals. A wait or skipped step is not evidence of parallel work. */
export function overlapping(step: WorkflowStepRun, rows: WorkflowStepRun[]) {
  function interval(row: WorkflowStepRun) {
    if (['Skipped', 'Waiting'].includes(row.State)) return;
    const start = Date.parse(row.StartedAt),
      end = row.State === 'Running' ? Infinity : Date.parse(row.UpdatedAt);
    if (Number.isFinite(start) && end > start) return [start, end] as const;
  }
  const span = interval(step);
  if (!span) return [];
  const path = step.StepPath ?? step.NodeId;
  return rows.filter((other) => {
    const otherPath = other.StepPath ?? other.NodeId;
    if (path === otherPath || path.startsWith(otherPath + '/') || otherPath.startsWith(path + '/')) return false;
    const period = interval(other);
    return period && Math.max(span[0], period[0]) < Math.min(span[1], period[1]);
  });
}
