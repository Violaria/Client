import type { ArtifactRef, WorkflowActivityPage } from '@armillary/protocol';
import { Failure, ownedBySession, validate } from '../../protocol.ts';
export function activityPage(value: unknown, path: string, after: string): WorkflowActivityPage {
  validate('WorkflowActivityPage', value);
  const page = value as WorkflowActivityPage;
  let previous = BigInt(after);
  for (const item of page.Items) {
    const next = BigInt(item.Sequence);
    if (item.StepPath !== path || next <= previous)
      throw new Failure('Protocol.Identity', 'Activity path or order differs');
    previous = next;
    if (item.Kind === 'Tool' && item.Result !== undefined) validate('ToolResult', item.Result);
    if (
      item.Approval &&
      (item.Approval.Workflow?.StepPath !== path ||
        item.Approval.Workflow.Attempt !== item.Attempt ||
        item.Approval.Call.Id !== item.Id)
    )
      throw new Failure('Protocol.Identity', 'Approval differs from its activity');
  }
  if (BigInt(page.NextCursor) !== previous) throw new Failure('Protocol.Invalid', 'Activity cursor differs');
  return page;
}
export function nodeArtifacts(output: unknown, session: string): ArtifactRef[] {
  if (!output || typeof output !== 'object' || !('Artifacts' in output) || !Array.isArray(output.Artifacts)) return [];
  return output.Artifacts.slice(0, 16).flatMap((item: unknown) => {
    try {
      validate('ArtifactRef', item);
      const ref = item as ArtifactRef;
      return ownedBySession(ref, session) ? [ref] : [];
    } catch {
      return [];
    }
  });
}
