/** What happens in a Session while this page is behind others, said by the browser. */

/** Whether the person can still be asked. Browsers offer notifications on a secure origin alone. */
export function askable(): boolean {
  return 'Notification' in window && window.isSecureContext && Notification.permission === 'default';
}

/** Shows one notice. */
export function say(title: string, body: string, tag: string, open: () => void): void {
  if (!document.hidden || !('Notification' in window) || Notification.permission !== 'granted') return;
  const shown = new Notification(title, { body, tag });
  shown.onclick = () => {
    window.focus();
    shown.close();
    open();
  };
}
