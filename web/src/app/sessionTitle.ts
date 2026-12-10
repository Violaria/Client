/** What a Session is about: the start of its first message, read from its history when nothing nearer has it. */
import { useEffect, useState, type RefObject } from 'react';
import { supports, type Api } from '../api.ts';
import { history } from '../features/history/client.ts';
import type { Snapshot } from '../protocol.ts';

const known = new Map<string, string>();

export function excerpt(text?: string) {
  return Array.from(text?.trim().replace(/\s+/gu, ' ') ?? '')
    .slice(0, 64)
    .join('');
}
export function conversationTitle(snapshot: Snapshot) {
  const first = snapshot.messages.find((message) => message.role === 'user' && !message.source);
  return excerpt(first?.blocks.find((block) => block.kind === 'text')?.text);
}
/** Reads the title again after the name of the Session changed. */
export function forgetTitle(api: Api, session: string) {
  known.delete(`${api.hostId}/${session}`);
}
/** The title of a Session; `current` is the title its open conversation gives. Read once `row` is in sight. */
export function useSessionTitle(
  api: Api | undefined,
  session: string | undefined,
  row: RefObject<HTMLElement | null>,
  current = '',
) {
  const key = `${api?.hostId ?? ''}/${session ?? ''}`;
  const [read, setRead] = useState<{ key: string; title: string }>();
  const title = current || (read?.key === key ? read.title : '') || known.get(key) || '';
  useEffect(() => {
    if (current) known.set(key, current);
  }, [key, current]);
  useEffect(() => {
    if (title || !api || !session || !supports(api, 'sessionHistory') || !row.current) return;
    const controller = new AbortController();
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      observer.disconnect();
      // Use one bounded preview page per visible row. Opening a conversation supplies its canonical first message.
      void history(api, session, '', undefined, controller.signal)
        .then((page) => {
          if (controller.signal.aborted) return;
          const first = page.items
            .slice()
            .reverse()
            .find((item) => item.role === 'user');
          const found = excerpt(first?.preview);
          if (found) known.set(key, found);
          setRead({ key, title: found });
        })
        .catch(() => {
          // A preview is optional. The list already supplies a recipe and workspace.
        });
    });
    observer.observe(row.current);
    return () => {
      observer.disconnect();
      controller.abort();
    };
  }, [api, session, key, title, row]);
  return title;
}
