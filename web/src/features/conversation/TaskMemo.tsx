import type { TaskMemo, TaskMemoTask } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { MessageArgs } from '../../messages.ts';
import { Fold } from '../inspector/parts.tsx';

const STATES: Record<TaskMemoTask['State'], keyof MessageArgs> = {
  Pending: 'taskStatePending',
  InProgress: 'taskStateInProgress',
  Done: 'taskStateDone',
  Dropped: 'taskStateDropped',
};
const CLOSED = ['Done', 'Dropped'];

/** The tasks of the Session's workspace and how far they are, with the notes behind them. */
export function TaskMemoView({ value, t }: { value: TaskMemo; t: Translate }) {
  const { Tasks: tasks } = value;
  const open = tasks.filter((task) => !CLOSED.includes(task.State));
  const closed = tasks.filter((task) => CLOSED.includes(task.State));
  return (
    <section className="task-memo" aria-label={t('taskMemoTitle')}>
      <div className="part-head">
        <h3>{t('taskMemoTitle')}</h3>
        {tasks.length > 0 && (
          <small>
            {closed.length} / {tasks.length}
          </small>
        )}
      </div>
      {tasks.length > 0 && (
        <>
          <progress max={tasks.length} value={closed.length} aria-label={t('taskMemoTitle')} />
          <ol className="task-memo-tasks">
            {[...open, ...closed].map((task) => (
              <li key={task.Id} data-state={task.State} title={t(STATES[task.State])}>
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <circle cx="8" cy="8" r="6" />
                  {task.State === 'Done' && <path d="M5.2 8.2l2 2 3.6-4" />}
                </svg>
                <span>{task.Title}</span>
              </li>
            ))}
          </ol>
        </>
      )}
      {(value.Summary || value.Plan || value.Quotes.length > 0) && (
        <Fold label={t('inspectMore')}>
          {value.Summary && <p>{value.Summary}</p>}
          {value.Plan && <p className="task-memo-plan">{value.Plan}</p>}
          {value.Quotes.map((quote) => (
            <blockquote key={quote.MessageId}>{quote.Text}</blockquote>
          ))}
        </Fold>
      )}
    </section>
  );
}
