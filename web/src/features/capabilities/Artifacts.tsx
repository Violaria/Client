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
    unique = [...new Map(items.map((ref) => [ref.id, ref])).values()];
  // The record a call keeps beside its pictures is in the details of the call.
  const media = unique.filter((ref) => ref.mediaType !== 'application/json');
  return (
    <div className="artifact-actions">
      {(media.length ? media : unique).map((ref) => (
        <div key={ref.id} className="artifact">
          <Preview api={api} session={session} artifact={ref} t={t} report={report} />
          <div className="artifact-foot">
            <span title={ref.id}>
              {ref.mediaType.split('/').at(-1)!.toUpperCase()} · {size(Number(ref.size))}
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
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  // A link may name the picture it opens.
  const [open, setOpen] = useState(() => new URLSearchParams(location.search).get('artifact') === artifact.id);
  function close() {
    const address = new URL(location.href);
    address.searchParams.delete('artifact');
    history.replaceState(history.state, '', address);
    setOpen(false);
  }
  const image = ['image/png', 'image/jpeg'].includes(artifact.mediaType);
  const audio = artifact.mediaType === 'audio/wav';
  const video = artifact.mediaType === 'video/mp4';
  const shown = image || audio || video;
  useEffect(() => {
    if (!shown) return;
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
  }, [api, artifact.id, shown, report, session]);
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
      {open && (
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
      )}
    </>
  );
}
