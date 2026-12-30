import { useEffect, useState } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { watchScreen } from './client.ts';

export function LiveScreen({ api, id, revision, t }: { api: Api; id: string; revision: number; t: Translate }) {
  const [frame, setFrame] = useState<string>();
  const [failed, setFailed] = useState(false);
  const [attempt, retry] = useState(0);
  useEffect(() => {
    let stop: (() => void) | undefined;
    function resume() {
      stop?.();
      setFrame(undefined);
      setFailed(false);
      if (document.hidden) return;
      stop = watchScreen(
        api,
        id,
        revision,
        setFrame,
        () => {
          setFrame(undefined);
          setFailed(true);
        },
        () => setFrame(undefined),
      );
    }
    resume();
    document.addEventListener('visibilitychange', resume);
    return () => {
      stop?.();
      document.removeEventListener('visibilitychange', resume);
    };
  }, [api, id, revision, attempt]);
  return (
    <div className="mobile-live">
      {frame ? (
        <img src={frame} draggable={false} alt={t('phoneWatch')} />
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
