import { useRef, useSyncExternalStore } from 'react';
import type { AttentionKind, SessionView } from '@armillary/protocol';
import type { Api } from '../api.ts';
import { formatDate, stateText, type Translate } from '../l10n.ts';
import { place } from '../features/folders/folders.ts';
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
  /** Shows the Session; `apart` in a tab of its own. */
  choose: (id: string, apart?: boolean) => void;
}) {
  const row = useRef<HTMLButtonElement>(null);
  const title = useSessionTitle(api, session.Id, row, currentTitle);
  const name = title || session.Worktree?.Name || session.Recipe.Id;
  return (
    <button
      ref={row}
      className={selected ? 'session chosen' : 'session'}
      aria-current={selected ? 'page' : undefined}
      onClick={(event) => choose(session.Id, event.ctrlKey || event.metaKey)}
      onAuxClick={(event) => {
        if (event.button === 1) choose(session.Id, true);
      }}
      title={name + ' · ' + place(session) + ' · ' + session.Id + ' · ' + formatDate(session.CreatedAt)}
    >
      <strong>
        {mark && (
          <i className="session-mark" data-kind={mark} role="img" aria-label={t('attentionKind', { Kind: mark })} />
        )}
        {name}
      </strong>
      {session.Tags?.map((tag) => (
        <span key={tag}>#{tag}</span>
      ))}
      {session.State !== 'Active' && <span>{stateText(t, session.State)}</span>}
    </button>
  );
}
