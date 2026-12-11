/** The Session activity list: one row for each Session, saying what it is about, how it stands and when. */
import { useRef, useState, type DragEvent } from 'react';
import type { AttentionItem } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { formatDate } from '../../l10n.ts';
import { useSessionTitle } from '../../app/sessionTitle.ts';
import { age, sessionActivity } from './activity.ts';

/** The rows shown before the rest is asked for. */
const ROWS = 8;

interface Row {
  item: AttentionItem;
  /** The Host the titles come from; without it a row is named by its Recipe. */
  api?: Api;
  t: Translate;
  open?: () => void;
  href?: string;
  onDragStart?: (event: DragEvent<HTMLElement>) => void;
}
function ActivityRow({ item, api, t, open, href, onDragStart }: Row) {
  const row = useRef<HTMLElement>(null);
  const session = item.Subject.SessionId;
  const title = useSessionTitle(api, session, row);
  const name = title || item.Recipe?.Id || session?.slice(0, 8) || item.Reason;
  const content = (
    <>
      <span className="activity-mark" aria-hidden="true" />
      <span className="activity-name">{name}</span>
      <span className="activity-state">{t('attentionKind', { Kind: item.Kind })}</span>
      <span className="activity-recipe">{title ? item.Recipe?.Id : ''}</span>
      <time dateTime={item.CreatedAt} title={formatDate(item.CreatedAt)}>
        {age(t, item.CreatedAt)}
      </time>
    </>
  );
  const common = {
    className: 'activity-row',
    'data-kind': item.Kind,
    title: [name, session].filter(Boolean).join(' · '),
  };
  return href ? (
    <a {...common} ref={(element) => void (row.current = element)} href={href} rel="noreferrer">
      {content}
    </a>
  ) : (
    <button
      {...common}
      ref={(element) => void (row.current = element)}
      draggable={!!onDragStart}
      onDragStart={onDragStart}
      onClick={open}
    >
      {content}
    </button>
  );
}

export function Activity({
  items,
  api,
  t,
  open,
  href,
  drag,
  seen,
}: {
  items: readonly AttentionItem[];
  api?: Api;
  t: Translate;
  open?: (item: AttentionItem) => void;
  href?: (item: AttentionItem) => string | undefined;
  drag?: (event: DragEvent<HTMLElement>, item: AttentionItem) => void;
  /** Marks every outcome seen. */
  seen?: () => void;
}) {
  const [all, setAll] = useState(false);
  const rows = sessionActivity(items);
  const shown = all ? rows : rows.slice(0, ROWS);
  const outcomes = items.some((item) => item.Kind === 'Completed' || item.Kind === 'Failed');
  const left = rows.length - shown.length;
  return (
    <div className="activity">
      {shown.map((item) => (
        <ActivityRow
          key={item.Subject.SessionId ?? item.Id}
          item={item}
          api={api}
          t={t}
          open={open && (() => open(item))}
          href={href?.(item)}
          onDragStart={drag && ((event) => drag(event, item))}
        />
      ))}
      {(left > 0 || (seen && outcomes)) && (
        <div className="activity-actions">
          {left > 0 && <button onClick={() => setAll(true)}>{t('attentionMore', { Amount: String(left) })}</button>}
          {seen && outcomes && <button onClick={seen}>{t('attentionSeenAll')}</button>}
        </div>
      )}
    </div>
  );
}
