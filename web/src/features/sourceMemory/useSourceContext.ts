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
    citation: SourceMemoryContext['Recalls'][number]['Selections'][number]['Citation'],
  ) {
    try {
      setOriginal(
        await client.call<MemoryCitationResult>('Citations/Read', {
          ...access,
          Read: { Citation: citation, MaxBytes: 131072 },
        }),
      );
    } catch (e) {
      report(e);
    }
  }
  return { original, setOriginal, read };
}
