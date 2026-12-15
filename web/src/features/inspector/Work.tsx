import { useEffect } from 'react';
import type { Api } from '../../api.ts';
import { supports } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import type { Snapshot } from '../../protocol.ts';
import { Agents } from '../agents/Agents.tsx';
import { Artifacts } from '../capabilities/Artifacts.tsx';
import type { useSessionMedia } from '../capabilities/useSessionMedia.ts';
import { TaskMemoView } from '../conversation/TaskMemo.tsx';
import { Crons } from '../crons/Crons.tsx';
import { JobRows } from '../jobs/JobRows.tsx';
import type { Page } from './page.ts';
import { Group } from './parts.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

/** What can be added to the work of a Session. */
export type Adding = 'agent' | 'cron';

/** The work of a Session: its notes, Jobs, Agents, schedules and files; or the one of them that is open. */
export function Work({
  api,
  t,
  report,
  snapshot,
  jobRevision,
  live,
  media,
  page,
  open,
  adding,
  added,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  snapshot: Snapshot;
  jobRevision: number;
  live: boolean;
  media: ReturnType<typeof useSessionMedia>;
  page?: Page;
  open: (page: Page) => void;
  adding?: Adding;
  added: () => void;
}) {
  const { Session: session, ConfigSnapshot: config } = snapshot;
  const shared = { api, t, report, session: session.Id, page, open };
  useEffect(() => {
    void media.load();
  }, [session.Id]);
  return (
    <div className="inspector-work">
      {!page && snapshot.TaskMemo && <TaskMemoView value={snapshot.TaskMemo} t={t} />}
      <JobRows
        {...shared}
        revision={jobRevision}
        live={live}
        messages={snapshot.Messages}
        tools={config.ToolDefinitions}
      />
      {supports(api, 'SessionAgents') && (
        <Agents
          {...shared}
          revision={snapshot.Cursor}
          snapshot={config}
          closed={['Closed', 'Closing'].includes(session.State)}
          adding={adding === 'agent'}
          added={added}
        />
      )}
      {supports(api, 'SessionCronTools') && (
        <Crons
          {...shared}
          revision={snapshot.Cursor}
          closed={session.State === 'Closed'}
          adding={adding === 'cron'}
          added={added}
        />
      )}
      {!page && !!media.page?.Items.length && (
        <Group label={t('inspectFiles')}>
          <Artifacts api={api} session={session.Id} items={media.page.Items} t={t} report={report} />
          {media.page.NextBefore && (
            <div className="info-more">
              <button disabled={media.busy} onClick={() => void media.load(media.page!.NextBefore)}>
                {t('mediaOlder')}
              </button>
            </div>
          )}
        </Group>
      )}
      {!page && <Vacant icon="task" label={t('inspectWorkEmpty')} />}
    </div>
  );
}
