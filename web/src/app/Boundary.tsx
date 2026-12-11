import { Component, type ReactNode } from 'react';
import type { Translate } from '../l10n.ts';

/** Keeps a fault in one view from taking the rest of the page with it. */
export class Boundary extends Component<{ t: Translate; children: ReactNode }, { error?: Error }> {
  override state: { error?: Error } = {};
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  override render() {
    const { t, children } = this.props;
    const { error } = this.state;
    if (!error) return children;
    return (
      <section className="view-fault" role="alert">
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M8 4.5v4.5M8 11.5v.01" />
        </svg>
        <p>{t('viewFault')}</p>
        <code>{error.message}</code>
        <button type="button" onClick={() => location.reload()}>
          {t('refresh')}
        </button>
      </section>
    );
  }
}
