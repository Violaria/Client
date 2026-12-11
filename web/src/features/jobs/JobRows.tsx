import { useEffect, useMemo } from 'react';
import type { Message, ToolDefinition } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { admissionText, type Translate } from '../../l10n.ts';
import { toolSubject } from '../conversation/tools.ts';
import type { Page } from '../inspector/page.ts';
import { Distance, Group, OpenRow, StateDot } from '../inspector/parts.tsx';
import { JobDetail } from './Jobs.tsx';
import { useJobs } from './useJobs.ts';

/** What the call that started a Job asked for, by the call's identity. */
function useSubjects(messages: readonly Message[]) {
  return useMemo(() => {
    const subjects = new Map<string, string>();
    for (const { Blocks: blocks } of messages)
      for (const { ToolCall: call } of blocks) {
        if (!call) continue;
        const input = (call.Arguments as { Input?: unknown } | null)?.Input;
        const subject = toolSubject(input) ?? toolSubject(call.Arguments);
        if (subject) subjects.set(call.Id, subject);
      }
    return subjects;
  }, [messages]);
}

/** The Jobs of a Session, or the one that is open. */
export function JobRows({
  api,
  session,
  revision,
  live,
  messages,
  tools,
  page,
  open,
  t,
  report,
}: {
  api: Api;
  session: string;
  revision: number;
  /** Whether the rows are on the screen, and so kept current. */
  live: boolean;
  messages: readonly Message[];
  tools: readonly ToolDefinition[];
  page?: Page;
  open: (page: Page) => void;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const jobs = useJobs(api, session, revision, report, { listed: true, live });
  const subjects = useSubjects(messages);
  const shown = page?.kind === 'job' ? page.id : '';
  useEffect(() => jobs.select(shown), [shown]);
  if (page?.kind === 'job')
    return <JobDetail key={page.id} api={api} session={session} tools={tools} t={t} report={report} jobs={jobs} />;
  if (page || !jobs.list.Items.length) return null;
  return (
    <Group label={t('jobs')}>
      {jobs.list.Items.map((job) => {
        const title = subjects.get(job.CallId) ?? job.Kind;
        return (
          <OpenRow
            key={job.Id}
            icon="task"
            title={title}
            detail={admissionText(t, job)}
            end={
              <>
                <Distance instant={job.CreatedAt} />
                <StateDot state={job.State} t={t} />
              </>
            }
            data-job-id={job.Id}
            open={() => open({ kind: 'job', id: job.Id, title })}
          />
        );
      })}
      {(jobs.paged || jobs.list.NextCursor) && (
        <div className="info-more">
          {jobs.paged && (
            <button type="button" onClick={jobs.latest}>
              {t('jobPrevious')}
            </button>
          )}
          {jobs.list.NextCursor && (
            <button type="button" onClick={jobs.older}>
              {t('jobMore')}
            </button>
          )}
        </div>
      )}
    </Group>
  );
}
