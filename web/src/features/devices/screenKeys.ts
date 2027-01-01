// Each viewer owns its own two-press sequence. Never select a target globally.
export function screenKeys() {
  let last: number | undefined;
  return (event: KeyboardEvent, now: number) => {
    if (event.repeat) return event.key === 'Escape' ? 'Held' : undefined;
    const previous = last;
    last = undefined;
    if (event.defaultPrevented || event.isComposing || event.metaKey || event.shiftKey || event.altKey) return;
    if (event.ctrlKey && event.code === 'Space') return 'Toggle';
    if (event.ctrlKey || event.key !== 'Escape') return;
    if (previous !== undefined && now >= previous && now - previous <= 1000) return 'Pause';
    last = now;
    return 'First';
  };
}
