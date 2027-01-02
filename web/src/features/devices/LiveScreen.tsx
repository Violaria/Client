import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '../../app/Menu.tsx';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { watchScreen } from './client.ts';

/** A small window that stays in front of the others. Only some browsers have it. */
interface Floating {
  requestWindow(size: { width: number; height: number }): Promise<Window>;
}
const floating = (window as { documentPictureInPicture?: Floating }).documentPictureInPicture;

export function LiveScreen({
  api,
  id,
  revision,
  t,
  configuration,
  take,
}: {
  api: Api;
  id: string;
  revision: number;
  t: Translate;
  configuration?: number;
  take?: () => void;
}) {
  const [frame, setFrame] = useState<string>();
  const [failed, setFailed] = useState<'Lost' | 'Guarded'>();
  const [attempt, retry] = useState(0);
  const pictureNode = useRef<HTMLImageElement>(null);
  const loads = useRef(0);
  const [fps, setFps] = useState<number>();
  const [pinned, setPinned] = useState<Window>();
  const ahead = useRef(false);
  async function pin() {
    const { naturalWidth: width = 0, naturalHeight: height = 0 } = pictureNode.current ?? {};
    if (!floating || !width) return;
    const scale = 480 / Math.max(width, height);
    const view = await floating.requestWindow({
      width: Math.round(width * scale),
      height: Math.round(height * scale),
    });
    view.document.title = t('phoneWatch');
    view.document.body.style.cssText = 'margin:0;background:#000;display:grid;height:100vh;overflow:hidden';
    ahead.current = true;
    view.addEventListener('pagehide', () => {
      ahead.current = false;
      setPinned(undefined);
      retry((count) => count + 1);
    });
    setPinned(view);
  }
  useEffect(() => () => pinned?.close(), [pinned]);
  useEffect(() => {
    let since = performance.now();
    function resetRate() {
      since = performance.now();
      loads.current = 0;
      setFps(undefined);
    }
    const timer = window.setInterval(() => {
      if (document.hidden && !ahead.current) return;
      const now = performance.now();
      setFps(Math.round((1000 * loads.current) / Math.max(1, now - since)));
      loads.current = 0;
      since = now;
    }, 1000);
    let stop: (() => void) | undefined;
    function resume() {
      // The pinned window is watched while this page is behind others.
      if (ahead.current && stop) return;
      stop?.();
      resetRate();
      setFrame(undefined);
      setFailed(undefined);
      if (document.hidden) return;
      stop = watchScreen(
        api,
        id,
        revision,
        (url) => {
          // An already decoded, identical JPEG needs no new DOM load event.
          const image = pictureNode.current;
          if (image?.complete && image.naturalWidth && image.src === url) loads.current++;
          setFrame(url);
        },
        (error) => {
          setFrame(undefined);
          const params = error instanceof Failure ? (error.params as { Capability?: string } | undefined) : undefined;
          setFailed(params?.Capability === 'Protected' ? 'Guarded' : 'Lost');
        },
        () => setFrame(undefined),
        configuration,
      );
    }
    resume();
    document.addEventListener('visibilitychange', resume);
    return () => {
      stop?.();
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', resume);
    };
  }, [api, id, revision, configuration, attempt]);
  return (
    <div className="mobile-live" data-preview={!!frame}>
      {frame && (
        <div className="mobile-monitor">
          <span>{t('phoneWatch')}</span>
          {fps !== undefined && <bdi dir="ltr">{fps} fps</bdi>}
          {floating && !pinned && (
            <button
              type="button"
              className="icon-button"
              title={t('screenPin')}
              aria-label={t('screenPin')}
              onClick={() => void pin().catch(() => {})}
            >
              <Icon name="pin" />
            </button>
          )}
          {take && (
            <button type="button" className="quiet" onClick={take}>
              {t('handoffTake')}
            </button>
          )}
        </div>
      )}
      {pinned &&
        frame &&
        createPortal(
          <img
            src={frame}
            alt={t('phoneWatch')}
            style={{ width: '100%', height: '100%', minHeight: 0, objectFit: 'contain' }}
          />,
          pinned.document.body,
        )}
      {frame ? (
        <img ref={pictureNode} src={frame} draggable={false} onLoad={() => loads.current++} alt={t('phoneWatch')} />
      ) : failed ? (
        <>
          {failed === 'Guarded' && <span role="status">{t('deviceInputBlocked')}</span>}
          <button type="button" className="quiet" onClick={() => retry(attempt + 1)}>
            {t('retry')}
          </button>
        </>
      ) : (
        <span role="status">{t('loading')}</span>
      )}
    </div>
  );
}
