import { useEffect, useRef, useState } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { watchScreen } from './client.ts';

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
  const [failed, setFailed] = useState(false);
  const [attempt, retry] = useState(0);
  const pictureNode = useRef<HTMLImageElement>(null);
  const loads = useRef(0);
  const [fps, setFps] = useState<number>();
  useEffect(() => {
    let since = performance.now();
    function resetRate() {
      since = performance.now();
      loads.current = 0;
      setFps(undefined);
    }
    const timer = window.setInterval(() => {
      if (document.hidden) return;
      const now = performance.now();
      setFps(Math.round((1000 * loads.current) / Math.max(1, now - since)));
      loads.current = 0;
      since = now;
    }, 1000);
    let stop: (() => void) | undefined;
    function resume() {
      stop?.();
      resetRate();
      setFrame(undefined);
      setFailed(false);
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
        () => {
          setFrame(undefined);
          setFailed(true);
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
  const picture = (
    <img ref={pictureNode} src={frame} draggable={false} onLoad={() => loads.current++} alt={t('phoneWatch')} />
  );
  return (
    <div className="mobile-live" data-preview={!!frame}>
      {frame && (
        <div className="mobile-monitor">
          <span>{t('phoneWatch')}</span>
          {fps !== undefined && <bdi dir="ltr">{fps} fps</bdi>}
          {take && (
            <button type="button" className="quiet" onClick={take}>
              {t('handoffTake')}
            </button>
          )}
        </div>
      )}
      {frame ? (
        take ? (
          <button
            className="mobile-take"
            type="button"
            aria-label={t('handoffTake')}
            title={t('handoffTake')}
            onPointerDown={(event) => {
              if (event.isPrimary) take();
            }}
            onWheel={take}
            onClick={(event) => {
              if (event.detail === 0) take();
            }}
          >
            {picture}
          </button>
        ) : (
          picture
        )
      ) : failed ? (
        <button type="button" className="quiet" onClick={() => retry(attempt + 1)}>
          {t('retry')}
        </button>
      ) : (
        <span role="status">{t('loading')}</span>
      )}
    </div>
  );
}
