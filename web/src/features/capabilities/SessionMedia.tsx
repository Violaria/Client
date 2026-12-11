import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Artifacts } from './Artifacts.tsx';
import { useSessionMedia } from './useSessionMedia.ts';

export function SessionMedia({
  api,
  session,
  t,
  report,
}: {
  api: Api;
  session: string;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const { page, busy, load, upload } = useSessionMedia(api, session, report);

  return (
    <details
      onToggle={(event) => {
        if (event.currentTarget.open && !page) void load();
      }}
    >
      <summary>{t('mediaAttachments')}</summary>
      {api.holds('Sessions:Write') && (
        <label>
          {t('artifactImport')}
          <input
            type="file"
            accept="image/png,image/jpeg,audio/wav,.wav"
            disabled={busy}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = '';
              if (!file) return;
              void upload(file);
            }}
          />
        </label>
      )}
      {page && <Artifacts api={api} session={session} items={page.Items} t={t} report={report} />}
      {page?.NextBefore && (
        <button disabled={busy} onClick={() => void load(page.NextBefore)}>
          {t('mediaOlder')}
        </button>
      )}
      {busy && <p role="status">{t('loading')}</p>}
    </details>
  );
}
