import React, { useCallback, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Configuration } from '../../src/features/configuration/Configuration.tsx';
import { Editors } from '../../src/features/configuration/editor.ts';
import { Api } from '../../src/api.ts';
import { translator, normalize } from '../../src/l10n.ts';
import '../../src/style.css';
const api = new Api();
api.hostId = 'model-editor-fixture';
api.csrf = 'fixture-csrf';
api.features = [];
const editors = new Editors(),
  t = translator(normalize(new URLSearchParams(location.search).get('language') ?? 'en'));
function Fixture() {
  const [error, setError] = useState('');
  const report = useCallback((e: unknown) => setError(String((e as { code?: string }).code ?? e)), []),
    changed = useCallback(async () => {}, []);
  return (
    <>
      <Configuration api={api} editors={editors} t={t} report={report} changed={changed} />
      <output data-error>{error}</output>
    </>
  );
}
createRoot(document.getElementById('root')!).render(<Fixture />);
