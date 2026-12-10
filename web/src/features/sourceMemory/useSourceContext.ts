import { useMemo, useState } from 'react';
import type { MemoryArchiveAccess, MemoryCitationResult, SourceMemoryContext } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { MemoryClient } from './client.ts';
export type SourceContextProps = {
  context: SourceMemoryContext;
  workspace: string;
  api: Api;
  t: Translate;
  report: (e: unknown) => void;
};
export function useSourceContext({ api, report }: SourceContextProps) {
  const client = useMemo(() => new MemoryClient(api), [api]);
  const [original, setOriginal] = useState<MemoryCitationResult | null>(null);
  async function read(
    access: MemoryArchiveAccess,
    citation: SourceMemoryContext['recalls'][number]['selections'][number]['citation'],
  ) {
    try {
      setOriginal(
        await client.call<MemoryCitationResult>('citations/read', { ...access, read: { citation, maxBytes: 131072 } }),
      );
    } catch (e) {
      report(e);
    }
  }
  return { original, setOriginal, read };
}
