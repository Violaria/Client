import type { ArtifactRef, WorkflowActivityPage } from '@armillary/protocol';
import { Failure, ownedBySession, validate } from '../../protocol.ts';
export function activityPage(value: unknown, path: string, after: string): WorkflowActivityPage {
  validate('WorkflowActivityPage', value);
  const page = value as WorkflowActivityPage;
  let previous = BigInt(after);
  for (const item of page.items) {
    const next = BigInt(item.sequence);
    if (item.stepPath !== path || next <= previous)
      throw new Failure('protocol.identity', 'Activity path or order differs');
    previous = next;
    if (item.kind === 'tool' && item.result !== undefined) validate('ToolResult', item.result);
    if (
      item.approval &&
      (item.approval.workflow?.stepPath !== path ||
        item.approval.workflow.attempt !== item.attempt ||
        item.approval.call.id !== item.id)
    )
      throw new Failure('protocol.identity', 'Approval differs from its activity');
  }
  if (BigInt(page.nextCursor) !== previous) throw new Failure('protocol.invalid', 'Activity cursor differs');
  return page;
}
export function nodeArtifacts(output: unknown, session: string): ArtifactRef[] {
  if (!output || typeof output !== 'object' || !('artifacts' in output) || !Array.isArray(output.artifacts)) return [];
  return output.artifacts.slice(0, 16).flatMap((item: unknown) => {
    try {
      validate('ArtifactRef', item);
      const ref = item as ArtifactRef;
      return ownedBySession(ref, session) ? [ref] : [];
    } catch {
      return [];
    }
  });
}
