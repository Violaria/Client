import { useEffect, useRef, useSyncExternalStore } from 'react';

type Request = { question: string; action: string; resolve: (confirmed: boolean) => void };

let queue: Request[] = [];
const listeners = new Set<() => void>();
function emit() {
  for (const listener of listeners) listener();
}
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Asks the operator to confirm an operation that cannot be taken back, in the console's own dialog. `action` names the
 * confirming button, as the page's own button does. Resolves to whether the operator confirmed.
 */
export function confirmAction(question: string, action: string) {
  return new Promise<boolean>((resolve) => {
    queue = [...queue, { question, action, resolve }];
    emit();
  });
}

function settle(confirmed: boolean) {
  const [first, ...rest] = queue;
  if (!first) return;
  queue = rest;
  emit();
  first.resolve(confirmed);
}

/** The one dialog every page confirms through; mounted once beside the notification stack. */
export function ConfirmHost({ cancel, title }: { cancel: string; title: string }) {
  const request = useSyncExternalStore(subscribe, () => queue[0]);
  const dialog = useRef<HTMLDialogElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const box = dialog.current;
    if (!box) return;
    if (request && !box.open) {
      box.showModal();
      // Cancelling is the safe default.
      keep.current?.focus();
    } else if (!request && box.open) box.close();
  }, [request]);
  return (
    <dialog
      ref={dialog}
      className="confirm-dialog"
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        settle(false);
      }}
      onClick={(event) => {
        // A click on the backdrop lands on the dialog itself.
        if (event.target === dialog.current) settle(false);
      }}
    >
      {request && (
        <div className="confirm-body">
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 4.5v4.5M8 11.5v.01" />
          </svg>
          <p>{request.question}</p>
          <div className="confirm-actions">
            <button ref={keep} type="button" onClick={() => settle(false)}>
              {cancel}
            </button>
            <button type="button" className="danger" onClick={() => settle(true)}>
              {request.action}
            </button>
          </div>
        </div>
      )}
    </dialog>
  );
}
