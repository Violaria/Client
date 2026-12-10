const MAX_LINES = 2_000;
const MAX_DIFF_CELLS = 200_000;

export interface PromptLine {
  kind: 'equal' | 'added' | 'removed';
  text: string;
}

export function displayPrompt(text: string): string {
  return text.replace(
    /[\x00-\x08\x0B-\x1F\x7F-\x9F\u202A-\u202E\u2066-\u2069]/gu,
    (character) => `\\u${character.charCodeAt(0).toString(16).padStart(4, '0')}`,
  );
}

export function promptDiff(before: string, after: string): PromptLine[] | null {
  const oldLines = before.split('\n');
  const newLines = after.split('\n');
  if (oldLines.length + newLines.length > MAX_LINES) return null;
  const width = newLines.length + 1;
  const cells = (oldLines.length + 1) * width;
  if (cells > MAX_DIFF_CELLS) return null;

  const lengths = new Uint16Array(cells);
  // Both axes include a zero sentinel at the end of their respective line array.
  const lengthAt = (old: number, next: number) => lengths[old * width + next]!;
  for (let old = oldLines.length - 1; old >= 0; old--) {
    for (let next = newLines.length - 1; next >= 0; next--) {
      const cell = old * width + next;
      lengths[cell] =
        oldLines[old] === newLines[next]
          ? 1 + lengthAt(old + 1, next)
          : Math.max(lengthAt(old + 1, next), lengthAt(old, next + 1));
    }
  }
  const result: PromptLine[] = [];
  let old = 0;
  let next = 0;
  while (old < oldLines.length || next < newLines.length) {
    const oldText = oldLines[old];
    const newText = newLines[next];
    if (oldText !== undefined && oldText === newText) {
      result.push({ kind: 'equal', text: oldText });
      old++;
      next++;
    } else if (oldText !== undefined && (newText === undefined || lengthAt(old + 1, next) >= lengthAt(old, next + 1))) {
      result.push({ kind: 'removed', text: oldText });
      old++;
    } else if (newText !== undefined) {
      result.push({ kind: 'added', text: newText });
      next++;
    }
  }
  return result;
}
