/** The Sessions being worked on, one tab each, and the notice the Protocol rule gives. */
import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { AttentionItem } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import { PolarChart } from '../../app/PolarChart.tsx';
import { useSessionTitle } from '../../app/sessionTitle.ts';
import { Activity } from './Activity.tsx';
import { askable, say } from './browserNotice.ts';
import { useAttention, type Tabs } from './hooks.ts';
import { priority } from './priority.ts';
import { HOME } from './tabs.ts';

/** What a Session is called: its title where the page has it, and what stands in for one. */
export type Naming = (session: string) => { title: string; fallback: string };

interface Named {
  api: Api;
  t: Translate;
  naming: Naming;
  session: string;
}
function SessionTab({
  api,
  t,
  naming,
  session,
  chosen,
  item,
  select,
  close,
}: Named & { chosen: boolean; item?: AttentionItem; select: () => void; close: () => void }) {
  const tab = useRef<HTMLDivElement>(null);
  const { title: current, fallback } = naming(session);
  const title = useSessionTitle(api, session || undefined, tab, current);
  const name = session === HOME ? t('conversationNew') : title || fallback;
  return (
    <div
      ref={tab}
      className="prompt-tab"
      data-active={chosen || undefined}
      onAuxClick={(event) => {
        if (event.button === 1) close();
      }}
    >
      <button type="button" role="tab" aria-selected={chosen} title={name} onClick={select}>
        {item && (
          <i
            className="session-mark"
            data-kind={item.Kind}
            role="img"
            aria-label={t('attentionKind', { Kind: item.Kind })}
          />
        )}
        {name}
      </button>
      <button
        type="button"
        className="prompt-tab-close"
        title={t('workbenchCloseTab')}
        aria-label={t('workbenchCloseTab')}
        onClick={close}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
        </svg>
      </button>
    </div>
  );
}

function Notice({
  api,
  t,
  naming,
  session,
  item,
  waiting,
  open,
  dismiss,
}: Named & { item: AttentionItem; waiting: number; open: () => void; dismiss: () => void }) {
  const box = useRef<HTMLElement>(null);
  const { title: current, fallback } = naming(session);
  const title = useSessionTitle(api, session || undefined, box, current);
  const [asking, setAsking] = useState(askable);
  const allow = async () => {
    const allowed = (await Notification.requestPermission()) === 'granted';
    setAsking(askable());
    toast(t(allowed ? 'notifyAllowed' : 'notifyRefused'), allowed ? undefined : 'info');
  };
  return (
    <aside ref={box} className="session-notice" role="status">
      <button type="button" onClick={open}>
        <i className="session-mark" data-kind={item.Kind} aria-hidden="true" />
        <strong>{t('attentionKind', { Kind: item.Kind })}</strong>
        <span>{title || fallback}</span>
        {waiting > 0 && <small>+{waiting}</small>}
      </button>
      {asking && (
        <button
          type="button"
          className="icon-button"
          aria-label={t('notifyAllow')}
          title={t('notifyAllow')}
          onClick={() => void allow()}
        >
          <Icon name="bell" />
        </button>
      )}
      <button type="button" className="icon-button" aria-label={t('dismiss')} title={t('dismiss')} onClick={dismiss}>
        <Icon name="close" />
      </button>
    </aside>
  );
}

/**
 * The Sessions page beside the list. `selected` is the Session on show and `conversation` its full view; with none,
 * `home` begins a new one.
 */
export function Workbench({
  api,
  t,
  report,
  tabs,
  selected,
  select,
  elsewhere,
  naming,
  listed,
  home,
  conversation,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  tabs: Tabs;
  selected: string;
  select: (session: string) => void;
  /** Opens the page of what belongs to no Session. */
  elsewhere: () => void;
  naming: Naming;
  /** Receives the attention items after every change, for the Session list to mark. */
  listed: (items: AttentionItem[]) => void;
  home: ReactNode;
  conversation: ReactNode;
}) {
  const attention = useAttention(api, true, selected || null, report);
  useEffect(() => listed(attention.items), [listed, attention.items]);
  const open = ({ Subject: { SessionId: session } }: AttentionItem) => (session ? select(session) : elsewhere());
  // The Session list marks what completed; the home page lists what needs the person or went wrong.
  const urgent = attention.items.filter((item) => priority(item.Kind) > 1);
  const { notice } = attention;
  const notify = useRef<() => void>(undefined);
  notify.current = () => {
    if (!notice) return;
    const { title, fallback } = naming(notice.Subject.SessionId ?? '');
    const kind = t('attentionKind', { Kind: notice.Kind });
    say(title || fallback || kind, kind, notice.Id, () => open(notice));
  };
  useEffect(() => notify.current?.(), [notice?.Id]);
  return (
    <div className="workbench">
      {tabs.list.length > 1 && (
        <div className="prompt-tabs session-tabs" role="tablist" aria-label={t('sessions')}>
          {tabs.list.map((session) => (
            <SessionTab
              key={session}
              api={api}
              t={t}
              naming={naming}
              session={session}
              chosen={session === selected}
              item={
                session === selected ? undefined : attention.items.find((item) => item.Subject.SessionId === session)
              }
              select={() => select(session)}
              close={() => tabs.close(session)}
            />
          ))}
          <button
            type="button"
            className="icon-button"
            title={t('workbenchNewTab')}
            aria-label={t('workbenchNewTab')}
            onClick={() => tabs.add(HOME)}
          >
            <Icon name="plus" />
          </button>
        </div>
      )}
      {selected ? (
        conversation
      ) : (
        <main className="session-home" aria-label={t('sessions')}>
          <PolarChart />
          {home}
          {urgent.length > 0 && <Activity items={urgent} api={api} t={t} open={open} seen={attention.seeAll} />}
        </main>
      )}
      {notice && notice.Subject.SessionId !== selected && (
        <Notice
          key={notice.Id}
          api={api}
          t={t}
          naming={naming}
          session={notice.Subject.SessionId ?? ''}
          item={notice}
          waiting={attention.waiting}
          open={() => {
            attention.dismiss();
            open(notice);
          }}
          dismiss={attention.dismiss}
        />
      )}
    </div>
  );
}
