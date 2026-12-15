import { CodeEditor } from '../../app/CodeEditor.tsx';
import { digest } from '../../digest.ts';
import { useRef, useState } from 'react';
import type {
  JobSummary,
  RunRequest,
  RunView,
  SessionView,
  WorkflowDefinition,
  WorkflowNodeManifest,
} from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Snapshot } from '../../protocol.ts';
import { stateText, type Translate } from '../../l10n.ts';
import { Jobs } from '../jobs/Jobs.tsx';
import {
  candidatePrompt,
  messageCandidate,
  trialDefinition,
  trialEffects,
  type PreviewTrial,
} from './workflowCandidate.ts';
import { equal, type Draft } from './editor.ts';
import { WorkflowTrial } from './WorkflowTrial.tsx';
import { Select } from '../../app/Select.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

export interface WorkflowSessionProps {
  session: string;
  sessions: SessionView[];
  selectSession: (id: string) => void;
  snapshot: Snapshot | null;
  send: (session: string, request: RunRequest) => Promise<RunView>;
  openSession: () => void;
  revision: number;
}
export function WorkflowSession({
  api,
  t,
  report,
  openCandidate,
  findJob,
  previewTrial,
  draft,
  nodes,
  session,
  sessions,
  selectSession,
  snapshot,
  send,
  openSession,
  revision,
}: WorkflowSessionProps & {
  api: Api;
  t: Translate;
  report: (e: unknown) => void;
  previewTrial: PreviewTrial;
  findJob: (session: string, run: string) => Promise<JobSummary | undefined>;
  openCandidate: (session: string, message: string) => Promise<void>;
  draft?: Draft;
  nodes: WorkflowNodeManifest[];
}) {
  const [instructions, setInstructions] = useState(''),
    [input, setInput] = useState('{}'),
    [busy, setBusy] = useState(false),
    [job, setJob] = useState(''),
    [absent, setAbsent] = useState('');
  let definition: WorkflowDefinition | undefined;
  try {
    if (draft) definition = trialDefinition(draft);
  } catch {
    /* The editor reports invalid fields. */
  }
  const effects =
    definition && snapshot ? trialEffects(definition, snapshot.ConfigSnapshot.WorkflowDefinitions ?? {}, nodes) : [];
  const writable =
    api.holds('Sessions:Write') && snapshot?.Session.Id === session && snapshot.Session.State === 'Active';
  const canPreview = supports(api, 'WorkflowSubmissionPreview');
  const submitting = useRef(false);
  async function perform(action: () => Promise<unknown>) {
    if (!writable || submitting.current) return;
    submitting.current = true;
    setBusy(true);
    try {
      await action();
    } catch (e) {
      report(e);
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }
  const bindings = snapshot?.ConfigSnapshot.WorkflowDefinitions ?? {};
  let alias = 'trial';
  for (let n = 1; Object.hasOwn(bindings, alias); n++) alias = 'trial' + n;
  return (
    <section className="workflow-session" aria-label={t('workflowSessionReview')}>
      <label>
        {t('sessionId')}{' '}
        <Select value={session} onChange={(e) => selectSession(e.target.value)}>
          <option value="">—</option>
          {sessions.map((s) => (
            <option key={s.Id}>{s.Id}</option>
          ))}
        </Select>
      </label>
      {snapshot && (
        <>
          <button type="button" onClick={openSession}>
            {t('workflowOpenSession')}
          </button>
          <label>
            {t('workflowAgentInstructions')}
            <textarea value={instructions} onChange={(e) => setInstructions(e.target.value)} />
          </label>
          <button
            type="button"
            disabled={!instructions.trim() || busy || !writable}
            onClick={() => void perform(() => send(session, { Input: candidatePrompt(instructions, nodes, draft) }))}
          >
            {t('workflowAskAgent')}
          </button>
          {snapshot.Messages.map((message) => {
            const candidate = messageCandidate(message);
            return (
              candidate && (
                <button
                  type="button"
                  key={message.Id}
                  onClick={() => void openCandidate(session, message.Id).catch(report)}
                >
                  {t('workflowOpenCandidate')} · {candidate.Definition.Id}@{candidate.Definition.Revision} ·{' '}
                  {message.Id}
                </button>
              )
            );
          })}
          {draft && api.holds('Configuration:Write') && (
            <>
              <label>
                {t('workflowTrialInput')}
                <CodeEditor value={input} onChange={setInput} rows={4} t={t} />
              </label>
              <p>{t('workflowTrialEffects')}</p>
              {!!effects.length && (
                <ul aria-label={t('fieldSideEffect')}>
                  {effects.map((effect, i) => (
                    <li key={i}>
                      <code>{effect}</code>
                    </li>
                  ))}
                </ul>
              )}
              <WorkflowTrial
                key={JSON.stringify([
                  api.hostId,
                  api.identity?.Principal.Id,
                  api.identity?.Credential,
                  api.identity?.Access,
                  session,
                  snapshot.Session.WorkspaceId,
                  writable,
                  alias,
                  input,
                  definition,
                  canPreview,
                ])}
                canPreview={canPreview}
                previewTrial={previewTrial}
                t={t}
                session={session}
                workspace={snapshot.Session.WorkspaceId}
                alias={alias}
                input={input}
                definition={definition}
                disabled={!writable || busy}
                perform={perform}
                send={send}
              />
            </>
          )}
          {snapshot.Runs.filter((r) => r.Workflow?.Candidate).map((run) => (
            <details key={run.Id}>
              <summary>
                {run.Workflow!.Candidate!.Id} · {run.Id} · {stateText(t, run.State)}
              </summary>
              <p>{t(equal(definition, run.Workflow!.Candidate) ? 'workflowTrialSame' : 'workflowTrialDifferent')}</p>
              <p>
                {t('candidateDigest')} · <code>{digest(run.Workflow!.Candidate)}</code>
              </p>
              <pre>{JSON.stringify(run.Workflow, null, 2)}</pre>
              {run.Error && <pre>{JSON.stringify(run.Error, null, 2)}</pre>}
              {snapshot.Approvals.filter((a) => a.SessionId === session && a.RunId === run.Id).map((a) => (
                <p key={a.Id}>
                  {a.Call.Name} · {stateText(t, a.Status)}
                </p>
              ))}
              {run.State === 'Completed' && !snapshot.Jobs?.some((j) => j.RunId === run.Id) && (
                <button
                  type="button"
                  onClick={() =>
                    void findJob(session, run.Id)
                      .then((found) => (found ? setJob(found.Id) : setAbsent(run.Id)))
                      .catch(report)
                  }
                >
                  {t('jobId')} · {t('refresh')}
                </button>
              )}
              {absent === run.Id && <Vacant icon="task" label={t('jobEmpty')} />}
              {snapshot.Jobs?.filter((j) => j.RunId === run.Id).map((j) => (
                <button key={j.Id} type="button" onClick={() => setJob(j.Id)}>
                  {t('jobId')} · {j.Id} · {stateText(t, j.State)}
                </button>
              ))}
            </details>
          ))}
          {job && (
            <Jobs
              key={session + job}
              api={api}
              t={t}
              report={report}
              session={session}
              tools={snapshot.ConfigSnapshot.ToolDefinitions}
              job={job}
              revision={revision}
            />
          )}
        </>
      )}
    </section>
  );
}
