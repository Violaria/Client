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
    definition && snapshot ? trialEffects(definition, snapshot.configSnapshot.workflowDefinitions ?? {}, nodes) : [];
  const writable =
    api.holds('sessions:write') && snapshot?.session.id === session && snapshot.session.state === 'active';
  const canPreview = supports(api, 'workflowSubmissionPreview');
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
  const bindings = snapshot?.configSnapshot.workflowDefinitions ?? {};
  let alias = 'trial';
  for (let n = 1; Object.hasOwn(bindings, alias); n++) alias = 'trial' + n;
  return (
    <section className="workflow-session" aria-label={t('workflowSessionReview')}>
      <label>
        {t('sessionId')}{' '}
        <Select value={session} onChange={(e) => selectSession(e.target.value)}>
          <option value="">—</option>
          {sessions.map((s) => (
            <option key={s.id}>{s.id}</option>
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
            onClick={() => void perform(() => send(session, { input: candidatePrompt(instructions, nodes, draft) }))}
          >
            {t('workflowAskAgent')}
          </button>
          {snapshot.messages.map((message) => {
            const candidate = messageCandidate(message);
            return (
              candidate && (
                <button
                  type="button"
                  key={message.id}
                  onClick={() => void openCandidate(session, message.id).catch(report)}
                >
                  {t('workflowOpenCandidate')} · {candidate.definition.id}@{candidate.definition.revision} ·{' '}
                  {message.id}
                </button>
              )
            );
          })}
          {draft && api.holds('configuration:write') && (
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
                  api.identity?.principal.id,
                  api.identity?.credential,
                  api.identity?.access,
                  session,
                  snapshot.session.workspaceId,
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
                workspace={snapshot.session.workspaceId}
                alias={alias}
                input={input}
                definition={definition}
                disabled={!writable || busy}
                perform={perform}
                send={send}
              />
            </>
          )}
          {snapshot.runs
            .filter((r) => r.workflow?.candidate)
            .map((run) => (
              <details key={run.id}>
                <summary>
                  {run.workflow!.candidate!.id} · {run.id} · {stateText(t, run.state)}
                </summary>
                <p>{t(equal(definition, run.workflow!.candidate) ? 'workflowTrialSame' : 'workflowTrialDifferent')}</p>
                <p>
                  {t('candidateDigest')} · <code>{digest(run.workflow!.candidate)}</code>
                </p>
                <pre>{JSON.stringify(run.workflow, null, 2)}</pre>
                {run.error && <pre>{JSON.stringify(run.error, null, 2)}</pre>}
                {snapshot.approvals
                  .filter((a) => a.sessionId === session && a.runId === run.id)
                  .map((a) => (
                    <p key={a.id}>
                      {a.call.name} · {stateText(t, a.status)}
                    </p>
                  ))}
                {run.state === 'completed' && !snapshot.jobs?.some((j) => j.runId === run.id) && (
                  <button
                    type="button"
                    onClick={() =>
                      void findJob(session, run.id)
                        .then((found) => (found ? setJob(found.id) : setAbsent(run.id)))
                        .catch(report)
                    }
                  >
                    {t('jobId')} · {t('refresh')}
                  </button>
                )}
                {absent === run.id && <p>{t('jobEmpty')}</p>}
                {snapshot.jobs
                  ?.filter((j) => j.runId === run.id)
                  .map((j) => (
                    <button key={j.id} type="button" onClick={() => setJob(j.id)}>
                      {t('jobId')} · {j.id} · {stateText(t, j.state)}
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
              tools={snapshot.configSnapshot.toolDefinitions}
              initialJob={job}
              revision={revision}
              fixedJob
              standalone
            />
          )}
        </>
      )}
    </section>
  );
}
