import { ProtocolLimits } from '@armillary/protocol';
import { useEffect, useRef, useState } from 'react';
import type { Translate } from '../../l10n.ts';

// Mount once per pending approval and exact preview digest. Losing
// visibility interrupts review. A timeout never triggers a decision.
const seconds: number = ProtocolLimits.SensitiveReviewSeconds;
export function ReviewButton({ disabled, approve, t }: { disabled: boolean; approve: () => void; t: Translate }) {
  const deadline = useRef(Infinity);
  const [remaining, setRemaining] = useState(seconds);
  useEffect(() => {
    let timer: number | undefined;
    function begin() {
      window.clearTimeout(timer);
      setRemaining(seconds);
      deadline.current = document.hidden ? Infinity : performance.now() + seconds * 1000;
      if (document.hidden) return;
      function tick() {
        const left = Math.max(0, deadline.current - performance.now());
        setRemaining(Math.ceil(left / 1000));
        if (left > 0) timer = window.setTimeout(tick, Math.min(left, 1000));
      }
      timer = window.setTimeout(tick, 1000);
    }
    begin();
    document.addEventListener('visibilitychange', begin);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', begin);
    };
  }, []);
  return (
    <button
      className="primary"
      type="button"
      disabled={disabled || remaining > 0}
      onClick={() => {
        if (!disabled && !remaining && !document.hidden && performance.now() >= deadline.current) approve();
      }}
    >
      {t('allow')}
      {remaining > 0 && <span aria-live="polite"> ({remaining})</span>}
    </button>
  );
}
