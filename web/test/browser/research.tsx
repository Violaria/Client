import React from 'react';
import { createRoot } from 'react-dom/client';
import { ResearchEvidence } from '../../src/features/research/Evidence.tsx';
import { translator } from '../../src/l10n.ts';
import { Failure } from '../../src/protocol.ts';
import type { Api } from '../../src/api.ts';
import { route } from '../../src/routes.ts';
import type { Route } from '../../src/routes.ts';
import fixtures from '../../../vendor/armillaryProtocolRust/fixtures.json';
const page = structuredClone(fixtures.find((f) => f.Valid && f.Type === 'ResearchPageEvidence')!.Value) as any;
const receipt = structuredClone(
  fixtures.find((f) => f.Valid && f.Type === 'EffectReceipt' && (f.Value as any).Kind === 'Research')!.Value,
) as any;
receipt.Research.Preview = structuredClone(
  fixtures.find((f) => f.Valid && f.Type === 'ToolPreview' && (f.Value as any).Research?.Action.Kind === 'Fetch')!
    .Value,
);
receipt.Research.RequestId = page.Id;
receipt.Research.Evidence.Owner = { Kind: 'Session', Id: page.SessionId };
page.Text.Text = '<script>window.injected=true</script><img src="https://external.invalid/track"> exact source 星月';
page.UnsupportedReason = undefined;
page.Status = 200;
page.TextArtifact ??= { ...page.Raw, Id: 'text' };
const collect = route('CollectResearchPage');
const api = {
  hostId: 'host',
  features: ['ResearchCollection'],
  artifact: async () => new Blob([JSON.stringify(page)]),
  request: async ({ path, method }: Route, input: any) => {
    if (path === route('ListConfig', { Kind: 'MemoryArchives' }).path)
      return [
        {
          Id: 'pages',
          Revision: 1,
          Identity: { Authority: 'host', SpaceId: 'web' },
          Scope: { Kind: 'Project', Key: 'w' },
          WorkspaceIds: ['w'],
          MaxSourceBytes: 8192,
          MaxTotalBytes: 65536,
          MaxVersions: 10,
        },
      ];
    if (path !== collect.path || method !== collect.method) throw Error('Unexpected request');
    const requests = JSON.parse(sessionStorage.getItem('test.requests') ?? '[]');
    requests.push(input);
    sessionStorage.setItem('test.requests', JSON.stringify(requests));
    if (requests.length === 1) throw new Failure('Connection.Failed', 'Lost response');
    return {
      OperationId: input.OperationId,
      SessionId: input.SessionId,
      EvidenceArtifactId: input.EvidenceArtifactId,
      Source: {
        Space: { Authority: 'host', SpaceId: 'web' },
        SourceId: 'page-source',
        Revision: 1,
        Epoch: 1,
        Digest: '0'.repeat(64),
      },
    };
  },
} as unknown as Api;
createRoot(document.getElementById('root')!).render(
  <ResearchEvidence
    api={api}
    session={page.SessionId}
    receipt={receipt.Research}
    t={translator('zh-Hans')}
    report={(e) => {
      document.getElementById('error')!.textContent = (e as Error).message;
    }}
  />,
);
