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
api.features = query.has('legacy') ? [] : ['workflowSubmissionPreview'];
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
      [revision, setRevision] = useState(definition.revision);
    const sessions = ['s', 'other'].map((id) => ({
      ...sessionView,
      id,
      workspaceId: id + '-ws',
    }));
    const selected = sessions.find((s) => s.id === session)!;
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
            kind: 'workflows',
            text: JSON.stringify({ ...definition, revision }),
            expected: '0',
            mode: 'canvas',
            buffers: {},
          }}
          snapshot={{
            session: selected,
            cursor: '0',
            messages: [],
            runs: [],
            approvals: [],
            configSnapshot: { ...config, workflowDefinitions: { trial: definition } },
          }}
          send={async (id, request) => (await api.request(route('createRun', { sessionId: id }), request)) as RunView}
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
