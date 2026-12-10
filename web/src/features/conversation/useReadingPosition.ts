import { useLayoutEffect, useRef } from 'react';

export type ReadingPositions = Map<string, number | 'latest'>;

/** Follow new output at the bottom, but retain the reader's position when they scroll back. */
export function useReadingPosition(session: string, positions: ReadingPositions) {
  const scroll = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = scroll.current;
    if (!element) return;
    const previous = positions.get(session) ?? 'latest';
    let follow = previous === 'latest';
    element.scrollTop = typeof previous === 'number' ? previous : element.scrollHeight;
    let last = element.scrollTop;
    function remember() {
      if (!element || !element.clientHeight) return;
      // Only the reader scrolls back: content that grows before this event leaves the position where it was.
      if (element.scrollHeight - element.scrollTop - element.clientHeight < 8) follow = true;
      else if (element.scrollTop < last) follow = false;
      last = element.scrollTop;
      positions.set(session, follow ? 'latest' : element.scrollTop);
    }
    const resize = new ResizeObserver(() => {
      if (follow && element.clientHeight) element.scrollTop = element.scrollHeight;
    });
    resize.observe(element);
    for (const child of element.children) resize.observe(child);
    element.addEventListener('scroll', remember, { passive: true });
    return () => {
      resize.disconnect();
      element.removeEventListener('scroll', remember);
    };
  }, [session, positions]);
  return scroll;
}
