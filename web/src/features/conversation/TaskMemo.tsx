import type { TaskMemo, TaskMemoTask } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { MessageArgs } from '../../messages.ts';

const STATES: Record<TaskMemoTask['state'], keyof MessageArgs> = {
  pending: 'taskStatePending',
  inProgress: 'taskStateInProgress',
  done: 'taskStateDone',
  dropped: 'taskStateDropped',
};
const MARKS: Record<TaskMemoTask['state'], string> = {
  pending: '○',
  inProgress: '◐',
  done: '●',
  dropped: '×',
};

/** The task memo of the Session's workspace: original words, summary, plan and tasks. */
export function TaskMemoView({ value, t }: { value: TaskMemo; t: Translate }) {
  const open = value.tasks.filter((task) => task.state === 'pending' || task.state === 'inProgress');
  const finished = value.tasks.filter((task) => task.state === 'done' || task.state === 'dropped');
  return (
    <aside className="context-measurement task-memo" aria-label={t('taskMemoTitle')}>
      <header>
        <strong>{t('taskMemoTitle')}</strong>
        <small>{t('taskMemoRevision', { revision: String(value.revision) })}</small>
      </header>
      {value.quotes.length > 0 && (
        <section>
          <h4>{t('taskMemoQuotes')}</h4>
          {value.quotes.map((quote) => (
            <blockquote key={quote.messageId}>
              {quote.text}
              {quote.truncated && <small>{t('taskMemoQuoteTruncated', { message: quote.messageId })}</small>}
            </blockquote>
          ))}
        </section>
      )}
      {value.summary && (
        <section>
          <h4>{t('taskMemoSummary')}</h4>
          <p>{value.summary}</p>
        </section>
      )}
      {value.plan && (
        <section>
          <h4>{t('taskMemoPlan')}</h4>
          <p className="task-memo-plan">{value.plan}</p>
        </section>
      )}
      {value.tasks.length > 0 && (
        <section>
          <h4>{t('taskMemoTasks')}</h4>
          <ol className="task-memo-tasks">
            {[...open, ...finished].map((task) => (
              <li key={task.id} data-state={task.state} title={t(STATES[task.state])}>
                <span aria-hidden="true">{MARKS[task.state]}</span>
                <span>{task.title}</span>
              </li>
            ))}
          </ol>
        </section>
      )}
    </aside>
  );
}
