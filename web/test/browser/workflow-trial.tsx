import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import type { RunView, SessionSnapshot, SessionView, WorkflowDefinition } from '@armillary/protocol';
import { Api } from '../../src/api.ts';
import { normalize, translator } from '../../src/l10n.ts';
import { route } from '../../src/routes.ts';
import { workflowTrialPreview } from '../../src/features/configuration/workflowCandidate.ts';
import { WorkflowSession } from '../../src/features/configuration/WorkflowSession.tsx';
import '../../src/style.css';

const query = new URLSearchParams(location.search);
const t = translator(normalize(query.get('language') ?? 'en'));
const api = new Api();
api.features = query.has('legacy') ? [] : ['WorkflowSubmissionPreview'];
api.csrf = 'fixture';
api.holds = () => true;
function start({
  definition,
  sessionView,
  config,
}: {
  definition: WorkflowDefinition;
  sessionView: SessionView;
  config: SessionSnapshot;
}) {
  function Fixture() {
    const [session, selectSession] = useState('s'),
      [error, setError] = useState(''),
      [revision, setRevision] = useState(definition.Revision);
    const sessions = ['s', 'other'].map((id) => ({
      ...sessionView,
      Id: id,
      WorkspaceId: id + '-ws',
    }));
    const selected = sessions.find((s) => s.Id === session)!;
    return (
      <>
        <button onClick={() => setRevision(revision + 1)}>Edit draft revision</button>
        <WorkflowSession
          api={api}
          t={t}
          session={session}
          sessions={sessions}
          selectSession={selectSession}
          report={(e) => setError(e instanceof Error && 'code' in e ? String(e.code) : String(e))}
          revision={0}
          openSession={() => {}}
          openCandidate={async () => {}}
          findJob={async () => undefined}
          previewTrial={workflowTrialPreview(api)}
          nodes={[]}
          draft={{
            kind: 'Workflows',
            text: JSON.stringify({ ...definition, Revision: revision }),
            expected: '0',
            mode: 'canvas',
            buffers: {},
          }}
          snapshot={{
            Session: selected,
            Cursor: '0',
            Messages: [],
            Runs: [],
            Approvals: [],
            ConfigSnapshot: { ...config, WorkflowDefinitions: { trial: definition } },
          }}
          send={async (id, request) => (await api.request(route('CreateRun', { SessionId: id }), request)) as RunView}
        />
        <output>{error}</output>
      </>
    );
  }
  createRoot(document.getElementById('root')!).render(<Fixture />);
}
void fetch('/fixture/workflow')
  .then((r) => r.json())
  .then(start);
