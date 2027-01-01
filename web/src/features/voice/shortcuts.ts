// One instance belongs to a single Session. A held key is never two presses.
export function voiceShortcut() {
  let previous: number | undefined;
  return (event: KeyboardEvent, open: boolean, now: number) => {
    if (event.repeat) return false;
    const last = previous;
    previous = undefined;
    if (event.defaultPrevented || event.isComposing || event.metaKey || event.shiftKey) return false;
    if (event.ctrlKey && event.altKey && event.code === 'KeyV' && !event.getModifierState('AltGraph')) return true;
    if (!open || event.key !== 'Escape' || event.ctrlKey || event.altKey) return false;
    if (last !== undefined && now >= last && now - last <= 1000) return true;
    previous = now;
    return false;
  };
}
