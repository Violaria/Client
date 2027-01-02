import React, { createRef } from 'react';
import { createRoot } from 'react-dom/client';
import type { PhoneView } from '@armillary/protocol';
import { Handoff, type HandoffMenu } from '../../src/features/devices/Handoff.tsx';
import { Api } from '../../src/api.ts';
import { translator, normalize } from '../../src/l10n.ts';
import '../../src/style.css';

const api = new Api();
api.hostId = 'fixture-host';
api.csrf = 'fixture-csrf';
const t = translator(normalize(new URLSearchParams(location.search).get('language') ?? 'en'));
const phone = { PhoneId: 'a'.repeat(64), Name: 'Lab phone' } as PhoneView;

createRoot(document.getElementById('root')!).render(
  <Handoff
    ref={createRef<HandoffMenu>()}
    human
    review={false}
    api={api}
    phone={phone}
    watch={undefined}
    control
    changed={() => {}}
    report={() => {}}
    t={t}
  />,
);
