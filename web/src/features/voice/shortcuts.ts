import type { Message } from '@armillary/protocol';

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

/** Whether the work since the person's last message uses a phone or a computer's screen. */
export function operating(messages: readonly Message[]): boolean {
  const from = messages.findLastIndex(
    ({ Role, Blocks }) => Role === 'User' && !Blocks.some((block) => block.ToolResult),
  );
  return usedDevice(messages.slice(from + 1));
}

/** Whether any of these messages used a phone or a computer's screen. */
export function usedDevice(messages: readonly Message[]): boolean {
  return messages.some(({ Blocks }) => Blocks.some(({ ToolCall: call }) => call && /^(Phone|Screen)/.test(call.Name)));
}
