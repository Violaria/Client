import React, { useCallback, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Candidates } from '../../src/features/conversation/Candidates.tsx';
import { Api } from '../../src/api.ts';
import { translator, normalize } from '../../src/l10n.ts';
import '../../src/style.css';
const api = new Api();
api.hostId = 'fixture-host';
api.csrf = 'fixture-csrf';
api.features = ['ModelCandidateSelection'];
const query = new URLSearchParams(location.search),
  t = translator(normalize(query.get('language') ?? 'en'));
function Fixture() {
  const [revision, setRevision] = useState(1),
    [state, setState] = useState<'Running' | 'Interrupted'>(
      query.get('mode') === 'recover' ? 'Interrupted' : 'Running',
    ),
    [error, setError] = useState('');
  const report = useCallback((e: unknown) => setError(String((e as { code?: string }).code ?? e)), []);
  const changed = useCallback(async () => {
    setState('Running');
    setRevision((v) => v + 1);
  }, []);
  return (
    <>
      <Candidates
        api={api}
        session="s"
        revision={String(revision)}
        runs={[{ Id: 'run', SessionId: 's', State: state, CreatedAt: '2026-11-10T00:00:00Z' }]}
        active={true}
        t={t}
        report={report}
        changed={changed}
      />
      <output>{error}</output>
    </>
  );
}
createRoot(document.getElementById('root')!).render(<Fixture />);
