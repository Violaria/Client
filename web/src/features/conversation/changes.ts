import type { Message } from '@armillary/protocol';

/** How many lines a unified diff adds and removes. */
export function counted(diff: string) {
  let added = 0;
  let removed = 0;
  let inside = false;
  for (const line of diff.split('\n')) {
    if (line.startsWith('@@')) inside = true;
    else if (inside && line.startsWith('+')) added += 1;
    else if (inside && line.startsWith('-')) removed += 1;
  }
  return { added, removed };
}

/** A file the Session changed: every change made to it, in order. */
export interface ChangedFile {
  path: string;
  added: number;
  removed: number;
  diffs: string[];
}

/** The files the tool calls in `messages` changed, in the order each was first changed. */
export function changedFiles(messages: readonly Message[]): ChangedFile[] {
  const files = new Map<string, ChangedFile>();
  for (const message of messages)
    for (const { ToolResult: toolResult } of message.Blocks) {
      const receipt = toolResult?.Receipt;
      if (receipt?.Kind !== 'FileChange' || receipt.FileChange.Outcome !== 'Applied') continue;
      const { Preview: preview } = receipt.FileChange;
      if (preview.Kind !== 'FileChange') continue;
      const { Path: path, Diff: diff } = preview.FileChange;
      const file = files.get(path) ?? { path, added: 0, removed: 0, diffs: [] };
      const { added, removed } = counted(diff);
      file.added += added;
      file.removed += removed;
      file.diffs.push(diff);
      files.set(path, file);
    }
  return [...files.values()];
}
