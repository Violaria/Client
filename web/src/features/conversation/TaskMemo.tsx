import type { TaskMemo, TaskMemoTask } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { MessageArgs } from '../../messages.ts';

const STATES: Record<TaskMemoTask['State'], keyof MessageArgs> = {
  Pending: 'taskStatePending',
  InProgress: 'taskStateInProgress',
  Done: 'taskStateDone',
  Dropped: 'taskStateDropped',
};
const MARKS: Record<TaskMemoTask['State'], string> = {
  Pending: '○',
  InProgress: '◐',
  Done: '●',
  Dropped: '×',
};

/** The task memo of the Session's workspace: original words, summary, plan and tasks. */
export function TaskMemoView({ value, t }: { value: TaskMemo; t: Translate }) {
  const open = value.Tasks.filter((task) => task.State === 'Pending' || task.State === 'InProgress');
  const finished = value.Tasks.filter((task) => task.State === 'Done' || task.State === 'Dropped');
  return (
    <aside className="context-measurement task-memo" aria-label={t('taskMemoTitle')}>
      <header>
        <strong>{t('taskMemoTitle')}</strong>
        <small>{t('taskMemoRevision', { Revision: String(value.Revision) })}</small>
      </header>
      {value.Quotes.length > 0 && (
        <section>
          <h4>{t('taskMemoQuotes')}</h4>
          {value.Quotes.map((quote) => (
            <blockquote key={quote.MessageId}>
              {quote.Text}
              {quote.Truncated && <small>{t('taskMemoQuoteTruncated', { Message: quote.MessageId })}</small>}
            </blockquote>
          ))}
        </section>
      )}
      {value.Summary && (
        <section>
          <h4>{t('taskMemoSummary')}</h4>
          <p>{value.Summary}</p>
        </section>
      )}
      {value.Plan && (
        <section>
          <h4>{t('taskMemoPlan')}</h4>
          <p className="task-memo-plan">{value.Plan}</p>
        </section>
      )}
      {value.Tasks.length > 0 && (
        <section>
          <h4>{t('taskMemoTasks')}</h4>
          <ol className="task-memo-tasks">
            {[...open, ...finished].map((task) => (
              <li key={task.Id} data-state={task.State} title={t(STATES[task.State])}>
                <span aria-hidden="true">{MARKS[task.State]}</span>
                <span>{task.Title}</span>
              </li>
            ))}
          </ol>
        </section>
      )}
    </aside>
  );
}
