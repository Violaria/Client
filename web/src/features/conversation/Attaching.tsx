import { useRef, useState, type ClipboardEvent, type DragEvent, type RefObject } from 'react';
import type { Translate } from '../../l10n.ts';

/** A file beside a message being written. */
export interface AttachedFile {
  id: string;
  name: string;
  mediaType: string;
  preview?: string;
}

/** Files given to a composer by dropping or pasting them, or from the file picker. */
export function useAttaching(enabled: boolean, add: (files: File[]) => void) {
  const picker = useRef<HTMLInputElement>(null);
  const [dragging, setDragging] = useState(false);
  const filled = (list: FileList | null) => Array.from(list ?? []).filter((file) => file.size > 0);
  return {
    dragging,
    picker,
    pick: () => picker.current?.click(),
    picked: (list: FileList | null) => {
      const files = filled(list);
      if (files.length) add(files);
    },
    /** For the form. */
    dropping: {
      onDragOver: (event: DragEvent) => {
        if (!enabled || !event.dataTransfer.types.includes('Files')) return;
        event.preventDefault();
        setDragging(true);
      },
      onDragLeave: () => setDragging(false),
      onDrop: (event: DragEvent) => {
        setDragging(false);
        const files = filled(event.dataTransfer.files);
        if (!enabled || !files.length) return;
        event.preventDefault();
        add(files);
      },
    },
    /** For the text area. */
    onPaste: (event: ClipboardEvent) => {
      const files = filled(event.clipboardData.files);
      if (!enabled || !files.length) return;
      event.preventDefault();
      add(files);
    },
  };
}

/** The hidden control that opens the file picker. */
export function FilePicker({
  picker,
  picked,
}: {
  picker: RefObject<HTMLInputElement | null>;
  picked: (list: FileList | null) => void;
}) {
  return (
    <input
      ref={picker}
      type="file"
      hidden
      multiple
      accept="image/png,image/jpeg,application/pdf,audio/wav,.wav"
      onChange={(event) => {
        picked(event.target.files);
        event.target.value = '';
      }}
    />
  );
}

/** The files that go with the message. */
export function AttachedFiles({
  files,
  remove,
  t,
}: {
  files: readonly AttachedFile[];
  remove: (id: string) => void;
  t: Translate;
}) {
  if (!files.length) return null;
  return (
    <ul className="attachments" aria-label={t('attachFile')}>
      {files.map((file) => (
        <li key={file.id}>
          {file.preview ? <img src={file.preview} alt="" /> : <span aria-hidden="true">{badge(file.mediaType)}</span>}
          <span title={file.name}>{file.name}</span>
          <button
            type="button"
            aria-label={t('attachRemove')}
            title={t('attachRemove')}
            onClick={() => remove(file.id)}
          >
            ×
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The short label of a file that has no preview. */
function badge(mediaType: string): string {
  return mediaType === 'application/pdf' ? 'PDF' : mediaType.startsWith('audio/') ? 'WAV' : 'IMG';
}
