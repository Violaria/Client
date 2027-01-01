import { useEffect, useState } from 'react';
import type { ArtifactRef } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { useArtifacts } from './useArtifacts.ts';
export function Artifacts({
  api,
  session,
  items,
  t,
  report,
}: {
  api: Api;
  session: string;
  items: ArtifactRef[];
  t: Translate;
  report: (error: unknown) => void;
}) {
  const c = useArtifacts(api, session, report),
    unique = [...new Map(items.map((ref) => [ref.Id, ref])).values()];
  // The record a call keeps beside its pictures is in the details of the call.
  const media = unique.filter((ref) => ref.MediaType !== 'application/json');
  return (
    <div className="artifact-actions">
      {(media.length ? media : unique).map((ref) => (
        <div key={ref.Id} className="artifact">
          <Preview api={api} session={session} artifact={ref} t={t} report={report} />
          <div className="artifact-foot">
            <span title={ref.Id}>
              {ref.MediaType.split('/').at(-1)!.toUpperCase()} · {size(Number(ref.Size))}
            </span>
            <button disabled={c.busy} onClick={() => void c.download(ref)}>
              {t('artifactDownload')}
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
function size(bytes: number) {
  const kibibyte = 1024;
  const mebibyte = kibibyte ** 2;
  if (bytes < kibibyte) return `${bytes} B`;
  return bytes < mebibyte ? `${Math.round(bytes / kibibyte)} KB` : `${(bytes / mebibyte).toFixed(1)} MB`;
}

function Preview({
  api,
  session,
  artifact,
  t,
  report,
}: {
  api: Api;
  session: string;
  artifact: ArtifactRef;
  t: Translate;
  report: (error: unknown) => void;
}) {
  // A link may name the picture it opens.
  const [open, setOpen] = useState(() => new URLSearchParams(location.search).get('artifact') === artifact.Id);
  function close() {
    const address = new URL(location.href);
    address.searchParams.delete('artifact');
    history.replaceState(history.state, '', address);
    setOpen(false);
  }
  const image = IMAGES.includes(artifact.MediaType);
  const audio = artifact.MediaType === 'audio/wav' || artifact.MediaType === 'audio/mpeg';
  const video = artifact.MediaType === 'video/mp4';
  const shown = image || audio || video;
  const { url, failed } = useArtifactUrl(api, session, artifact, shown, report);
  if (!shown || failed) return null;
  if (!url) return <div className="artifact-waiting" role="status" aria-label={t('loading')} />;
  if (video) return <video className="artifact-video" src={url} controls playsInline preload="metadata" />;
  return audio ? (
    <audio src={url} controls preload="none" />
  ) : (
    <>
      <button className="artifact-open" title={t('mediaPreview')} onClick={() => setOpen(true)}>
        <img className="artifact-preview" src={url} alt={t('mediaPreview')} />
      </button>
      {open && <FullImage url={url} t={t} close={close} />}
    </>
  );
}
const IMAGES = ['image/png', 'image/jpeg'];
/** The picture filling the window until a click or Escape closes it. */
function FullImage({ url, t, close }: { url: string; t: Translate; close: () => void }) {
  return (
    <dialog
      className="artifact-full"
      aria-label={t('mediaPreview')}
      ref={(node) => {
        if (node && !node.open) node.showModal();
      }}
      onClose={close}
      onClick={close}
    >
      <img src={url} alt={t('mediaPreview')} />
    </dialog>
  );
}
/** A local address for the bytes of `artifact` while the component shows it. */
export function useArtifactUrl(
  api: Api,
  session: string,
  artifact: ArtifactRef | undefined,
  enabled: boolean,
  report: (error: unknown) => void,
) {
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    setUrl(null);
    setFailed(false);
    if (!enabled || !artifact) return;
    let mediaUrl: string | undefined;
    let cancelled = false;
    void api
      .artifact(session, artifact)
      .then((blob) => {
        if (!cancelled) {
          mediaUrl = URL.createObjectURL(blob);
          setUrl(mediaUrl);
        }
      })
      .catch((error) => {
        if (cancelled) return;
        setFailed(true);
        report(error);
      });
    return () => {
      cancelled = true;
      if (mediaUrl) URL.revokeObjectURL(mediaUrl);
    };
  }, [api, artifact?.Id, enabled, report, session]);
  return { url, failed };
}

/** Attachments shown under a message, the rest counted. */
const ATTACHMENTS_SHOWN = 8;
/**
 * What a person attached to a message: pictures as thumbnails that open the full picture, other files as chips
 * that open the file.
 */
export function Attachments({
  api,
  session,
  items,
  t,
  report,
}: {
  api: Api;
  session: string;
  items: ArtifactRef[];
  t: Translate;
  report: (error: unknown) => void;
}) {
  if (!items.length) return null;
  const shown = items.slice(0, ATTACHMENTS_SHOWN);
  return (
    <ul className="message-attachments" aria-label={t('messageAttachments')}>
      {shown.map((ref) => (
        <li key={ref.Id}>
          {IMAGES.includes(ref.MediaType) ? (
            <Thumbnail api={api} session={session} artifact={ref} t={t} report={report} />
          ) : (
            <FileChip api={api} session={session} artifact={ref} t={t} report={report} />
          )}
        </li>
      ))}
      {items.length > shown.length && (
        <li className="message-attachments-more">
          {t('messageAttachmentsMore', {
            Count: items.length - shown.length,
            CountText: String(items.length - shown.length),
          })}
        </li>
      )}
    </ul>
  );
}
function Thumbnail({
  api,
  session,
  artifact,
  t,
  report,
}: {
  api: Api;
  session: string;
  artifact: ArtifactRef;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const [open, setOpen] = useState(false);
  const { url, failed } = useArtifactUrl(api, session, artifact, true, report);
  const label = describe(artifact);
  if (failed) return <span className="attachment-chip">{label}</span>;
  if (!url) return <span className="attachment-thumbnail waiting" role="status" aria-label={t('loading')} />;
  return (
    <>
      <button className="attachment-thumbnail" title={label} onClick={() => setOpen(true)}>
        <img src={url} alt={label} loading="lazy" />
      </button>
      {open && <FullImage url={url} t={t} close={() => setOpen(false)} />}
    </>
  );
}
function FileChip({
  api,
  session,
  artifact,
  t,
  report,
}: {
  api: Api;
  session: string;
  artifact: ArtifactRef;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const [busy, setBusy] = useState(false);
  async function open() {
    // The window opens with the click, so a popup blocker lets it through while the bytes load.
    const target = window.open('', '_blank');
    setBusy(true);
    try {
      const url = URL.createObjectURL(await api.artifact(session, artifact));
      if (target) target.location.href = url;
      else location.assign(url);
      setTimeout(() => URL.revokeObjectURL(url), 60_000);
    } catch (error) {
      target?.close();
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <button className="attachment-chip" title={artifact.Id} disabled={busy} onClick={() => void open()}>
      <span className="attachment-badge" aria-hidden="true">
        {badge(artifact.MediaType)}
      </span>
      <span>{busy ? t('loading') : describe(artifact)}</span>
    </button>
  );
}
function badge(mediaType: string) {
  return mediaType.split('/').at(-1)!.toUpperCase();
}
/** The type, the dimensions or length, and the size of an artifact. */
function describe(artifact: ArtifactRef) {
  const metadata = (artifact.Metadata ?? {}) as Record<string, unknown>;
  const parts = [badge(artifact.MediaType)];
  if (typeof metadata.Width === 'number' && typeof metadata.Height === 'number')
    parts.push(`${metadata.Width}×${metadata.Height}`);
  if (typeof metadata.DurationMs === 'number') parts.push(duration(metadata.DurationMs));
  parts.push(size(Number(artifact.Size)));
  return parts.join(' · ');
}
function duration(milliseconds: number) {
  const seconds = Math.round(milliseconds / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}
