import { useRef, useSyncExternalStore } from 'react';
import type { AttentionKind, SessionView } from '@armillary/protocol';
import type { Api } from '../api.ts';
import { formatDate, stateText, type Translate } from '../l10n.ts';
import { place } from '../features/folders/folders.ts';
import { dragView } from '../features/workbench/hooks.ts';
import { useSessionTitle } from './sessionTitle.ts';

const narrow = '(max-width: 800px)';
function subscribe(changed: () => void) {
  const query = matchMedia(narrow);
  query.addEventListener('change', changed);
  return () => query.removeEventListener('change', changed);
}
export function useNarrowDesk() {
  return useSyncExternalStore(subscribe, () => matchMedia(narrow).matches);
}
export function SessionRow({
  api,
  session,
  selected,
  mark,
  currentTitle,
  t,
  choose,
}: {
  api: Api;
  session: SessionView;
  selected: boolean;
  /** What the Session reports that the person has not seen. */
  mark?: AttentionKind;
  currentTitle: string;
  t: Translate;
  choose: (id: string) => void;
}) {
  const row = useRef<HTMLButtonElement>(null);
  const title = useSessionTitle(api, session.id, row, currentTitle);
  const name = title || session.worktree?.name || session.recipe.id;
  return (
    <button
      ref={row}
      className={selected ? 'session chosen' : 'session'}
      aria-current={selected ? 'page' : undefined}
      draggable
      onDragStart={(event) => dragView(event, { kind: 'session', session: session.id })}
      onClick={() => choose(session.id)}
      title={name + ' · ' + place(session) + ' · ' + session.id + ' · ' + formatDate(session.createdAt)}
    >
      <strong>
        {mark && (
          <i className="session-mark" data-kind={mark} role="img" aria-label={t('attentionKind', { kind: mark })} />
        )}
        {name}
      </strong>
      {session.tags?.map((tag) => (
        <span key={tag}>#{tag}</span>
      ))}
      {session.state !== 'active' && <span>{stateText(t, session.state)}</span>}
    </button>
  );
}
