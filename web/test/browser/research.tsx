import React from 'react';
import { createRoot } from 'react-dom/client';
import { ResearchEvidence } from '../../src/features/research/Evidence.tsx';
import { translator } from '../../src/l10n.ts';
import { Failure } from '../../src/protocol.ts';
import type { Api } from '../../src/api.ts';
import { route } from '../../src/routes.ts';
import type { Route } from '../../src/routes.ts';
import fixtures from '../../../vendor/armillaryProtocolRust/fixtures.json';
const page = structuredClone(fixtures.find((f) => f.valid && f.type === 'ResearchPageEvidence')!.value) as any;
const receipt = structuredClone(
  fixtures.find((f) => f.valid && f.type === 'EffectReceipt' && (f.value as any).kind === 'research')!.value,
) as any;
receipt.research.preview = structuredClone(
  fixtures.find((f) => f.valid && f.type === 'ToolPreview' && (f.value as any).research?.action.kind === 'fetch')!
    .value,
);
receipt.research.requestId = page.id;
receipt.research.evidence.owner = { kind: 'session', id: page.sessionId };
page.text.text = '<script>window.injected=true</script><img src="https://external.invalid/track"> exact source 星月';
page.unsupportedReason = undefined;
page.status = 200;
page.textArtifact ??= { ...page.raw, id: 'text' };
const collect = route('collectResearchPage');
const api = {
  hostId: 'host',
  features: ['researchCollection'],
  artifact: async () => new Blob([JSON.stringify(page)]),
  request: async ({ path, method }: Route, input: any) => {
    if (path === route('listConfig', { kind: 'memoryArchives' }).path)
      return [
        {
          id: 'pages',
          revision: 1,
          identity: { authority: 'host', spaceId: 'web' },
          scope: { kind: 'project', key: 'w' },
          workspaceIds: ['w'],
          maxSourceBytes: 8192,
          maxTotalBytes: 65536,
          maxVersions: 10,
        },
      ];
    if (path !== collect.path || method !== collect.method) throw Error('Unexpected request');
    const requests = JSON.parse(sessionStorage.getItem('test.requests') ?? '[]');
    requests.push(input);
    sessionStorage.setItem('test.requests', JSON.stringify(requests));
    if (requests.length === 1) throw new Failure('connection.failed', 'Lost response');
    return {
      operationId: input.operationId,
      sessionId: input.sessionId,
      evidenceArtifactId: input.evidenceArtifactId,
      source: {
        space: { authority: 'host', spaceId: 'web' },
        sourceId: 'page-source',
        revision: 1,
        epoch: 1,
        digest: '0'.repeat(64),
      },
    };
  },
} as unknown as Api;
createRoot(document.getElementById('root')!).render(
  <ResearchEvidence
    api={api}
    session={page.sessionId}
    receipt={receipt.research}
    t={translator('zh-Hans')}
    report={(e) => {
      document.getElementById('error')!.textContent = (e as Error).message;
    }}
  />,
);
