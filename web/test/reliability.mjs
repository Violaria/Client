import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { ClientState, Submissions } from '../src/app/state.ts';
import { Failure } from '../src/protocol.ts';
import { Api } from '../src/api.ts';
import { route } from '../src/routes.ts';
class Memory {
  values = new Map();
  getItem(k) {
    return this.values.get(k) ?? null;
  }
  setItem(k, v) {
    this.values.set(k, v);
  }
  removeItem(k) {
    this.values.delete(k);
  }
}
const exclusive = async (_key, operation) => operation();
const receipt = { Id: 'run', SessionId: 's', State: 'Completed', CreatedAt: '2026-11-05T00:00:00Z' };
test('control values survive reconnect and receipt must acknowledge them', async () => {
  const storage = new Memory();
  let state = new ClientState(storage, 'host', 'tab');
  const controls = { topK: 23, thinking: false };
  let submissions = new Submissions(state, exclusive, async () => {
    throw new Failure('Connection.Failed', 'response lost');
  });
  await assert.rejects(submissions.send('s', { Input: 'original', Controls: controls }));
  const key = state.pending('s').key;
  state = new ClientState(storage, 'host', 'tab');
  submissions = new Submissions(state, exclusive, async () => receipt);
  await assert.rejects(submissions.send('s', { Input: 'original', Controls: { topK: 9 } }), {
    code: 'Submission.Pending',
  });
  await assert.rejects(submissions.send('s'), { code: 'Protocol.Identity' });
  assert.equal(state.pending('s').key, key);
  submissions = new Submissions(state, exclusive, async (_s, p) => {
    assert.deepEqual(p.request.Controls, controls);
    return { ...receipt, Controls: controls };
  });
  await submissions.send('s');
  assert.equal(state.pending('s'), null);
});
test('reload retries original key and body while keeping edits and other drafts', async () => {
  const storage = new Memory();
  let state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'original');
  state.setDraft('other', '别的草稿');
  const seen = [];
  let submissions = new Submissions(state, exclusive, async (_s, p) => {
    seen.push(structuredClone(p));
    throw new Failure('Connection.Failed', 'Accepted but response lost');
  });
  await assert.rejects(submissions.send('s', { Input: 'original' }));
  state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'edited after loss');
  assert.equal(new ClientState(storage, 'host', 'other-tab').draft('s'), '');
  assert.equal(new ClientState(storage, 'another-host', 'tab').pending('s'), null);
  submissions = new Submissions(state, exclusive, async (_s, p) => {
    seen.push(structuredClone(p));
    return receipt;
  });
  await assert.rejects(submissions.send('s', { Input: 'different' }), { code: 'Submission.Pending' });
  assert.equal((await submissions.send('s')).run.Id, 'run');
  assert.equal(seen.length, 2);
  assert.equal(seen[0].key, seen[1].key);
  assert.deepEqual(seen[0].request, seen[1].request);
  assert.equal(state.pending('s'), null);
  assert.equal(state.draft('s'), 'edited after loss');
  assert.equal(state.draft('other'), '别的草稿');
});
test('only a first definite rejection clears pending; retries cannot disprove prior acceptance', async () => {
  const state = new ClientState(new Memory(), 'host', 'tab');
  state.setDraft('s', 'input');
  let submit = new Submissions(state, exclusive, async () => {
    throw new Failure('Session.NotActive', 'Rejected', true);
  });
  await assert.rejects(submit.send('s', { Input: 'input' }));
  assert.equal(state.pending('s'), null);
  assert.equal(state.draft('s'), 'input');
  submit = new Submissions(state, exclusive, async () => {
    throw new Failure('Connection.Failed', 'Unknown');
  });
  await assert.rejects(submit.send('s', { Input: 'input' }));
  submit = new Submissions(state, exclusive, async () => {
    throw new Failure('Auth.Required', 'Login expired', true);
  });
  await assert.rejects(submit.send('s'));
  assert.equal(state.pending('s').attempts, 2);
});
test('corrupt or unwritable client state prevents dispatch; wrong receipt retains intent', async () => {
  const storage = new Memory();
  const state = new ClientState(storage, 'host', 'tab');
  let calls = 0;
  const submit = new Submissions(state, exclusive, async () => {
    calls++;
    return { ...receipt, SessionId: 'wrong' };
  });
  storage.setItem(state.key('pending', 's'), 'broken');
  await assert.rejects(submit.send('s', { Input: 'x' }), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  storage.removeItem(state.key('pending', 's'));
  storage.setItem = () => {
    throw Error('Quota');
  };
  await assert.rejects(submit.send('s', { Input: 'x' }), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  storage.setItem = Memory.prototype.setItem;
  await assert.rejects(submit.send('s', { Input: 'x' }), { code: 'Protocol.Identity' });
  assert.equal(calls, 1);
  assert(state.pending('s'));
});
test('shared exclusive lock rejects overlapping tab dispatch', async () => {
  const storage = new Memory();
  let locked = false,
    release;
  let calls = 0;
  const lock = async (_key, operation) => {
    if (locked) throw new Failure('Submission.Busy', 'locked');
    locked = true;
    try {
      return await operation();
    } finally {
      locked = false;
    }
  };
  const first = new Submissions(new ClientState(storage, 'h', 'a'), lock, async () => {
    calls++;
    await new Promise((r) => (release = r));
    return receipt;
  });
  const second = new Submissions(new ClientState(storage, 'h', 'b'), lock, async () => {
    calls++;
    return receipt;
  });
  const running = first.send('s', { Input: 'a' });
  await assert.rejects(second.send('s', { Input: 'b' }), { code: 'Submission.Busy' });
  release();
  await running;
  assert.equal(calls, 1);
});
const event = (sequence, type = 'Model.Text', session = 's') => ({
  ProtocolVersion: '3.0',
  SessionId: session,
  Sequence: String(sequence),
  EventId: `${session}:${sequence}`,
  Type: type,
  Payload: { Text: '你好' },
});
const stream = (events) =>
  new Response(events.map((e) => `id: ${e.EventId}\nevent: armillary\ndata: ${JSON.stringify(e)}\n\n`).join(''), {
    headers: { 'Content-Type': 'text/event-stream' },
  });
const snapshot = {
  Session: {
    Id: 's',
    State: 'Active',
    Recipe: { Id: 'r', Revision: 1 },
    WorkspaceId: 'w',
    CreatedAt: '2026-11-05T00:00:00Z',
    Cursor: '4',
    Lifetime: 'Persistent',
    Activity: 'Idle',
  },
  Cursor: '4',
  Messages: [],
  Runs: [],
  Approvals: [],
  ConfigSnapshot: sessionSnapshot,
};
test('duplicate events are ignored and gap reloads a validated snapshot before resubscription', async () => {
  const saved = globalThis.fetch;
  const paths = [];
  const applied = [];
  let resets = 0;
  const controller = new AbortController();
  globalThis.fetch = async (path) => {
    paths.push(path);
    if (path.endsWith('After=0')) return stream([event(1), event(1)]);
    if (path.endsWith('After=1')) return stream([event(3)]);
    if (path.endsWith('/Sessions/s')) return Response.json(snapshot);
    if (path.endsWith('After=4')) return stream([event(5)]);
    throw Error(path);
  };
  try {
    await new Api().observe(
      's',
      '0',
      controller.signal,
      (e) => {
        applied.push(e.Sequence);
        if (e.Sequence === '5') controller.abort();
      },
      (s) => {
        assert.equal(s.Cursor, '4');
        resets++;
      },
    );
  } finally {
    globalThis.fetch = saved;
  }
  assert.deepEqual(applied, ['1', '5']);
  assert.equal(resets, 1);
  assert(paths.at(-1).endsWith('After=4'));
});
test('temporary connect failure retries but critical or foreign events stop immediately', async () => {
  const saved = globalThis.fetch;
  let calls = 0;
  const abort = new AbortController();
  try {
    globalThis.fetch = async () => {
      if (++calls === 1) throw TypeError('offline');
      return stream([event(1)]);
    };
    await new Api().observe('s', '0', abort.signal, () => abort.abort());
    assert.equal(calls, 2);
    for (const bad of [event(1, 'Future.Critical'), event(1, 'Model.Text', 'foreign')]) {
      calls = 0;
      globalThis.fetch = async () => {
        calls++;
        return stream([bad]);
      };
      await assert.rejects(new Api().observe('s', '0', new AbortController().signal, () => {}));
      assert.equal(calls, 1);
    }
  } finally {
    globalThis.fetch = saved;
  }
});
const access = {
  Scopes: [],
  Grants: { Models: { Kind: 'All' }, Recipes: { Kind: 'All' }, Workspaces: { Kind: 'All' } },
};
const identity = {
  Principal: { Id: 'owner', Name: 'Owner', Status: 'Active', Access: access, CreatedAt: '2026-11-13T00:00:00Z' },
  Credential: { Kind: 'Browser', KeyId: 'fixturekey0001', ExpiresAt: '2026-11-13T12:00:00Z' },
  Access: access,
};
test('a command refused for its CSRF token reads the token again and is sent once more', async () => {
  const saved = globalThis.fetch;
  const calls = [];
  let stale = 1;
  const refused = () =>
    Response.json(
      {
        Error: {
          Code: 'Auth.Csrf',
          Class: 'Forbidden',
          Message: 'stale',
          Params: {},
          RequestId: 'r',
          Retryable: false,
        },
      },
      { status: 403 },
    );
  globalThis.fetch = async (path, init) => {
    calls.push(`${init.method} ${path} ${init.headers['X-CSRF-Token'] ?? ''}`.trim());
    if (path === route('BrowserLogin').path)
      return Response.json({ CsrfToken: 'fresh'.padEnd(32, '0'), Identity: identity });
    return stale-- > 0 ? refused() : Response.json({ ok: true });
  };
  try {
    const api = new Api();
    api.csrf = 'old';
    assert.deepEqual(await api.request(route('PauseSession', { SessionId: 's' })), { ok: true });
    assert.deepEqual(calls, [
      'POST /Api/V3/Sessions/s/Pause old',
      'POST /Api/V3/Auth old',
      `POST /Api/V3/Sessions/s/Pause ${'fresh'.padEnd(32, '0')}`,
    ]);
    // The command is repeated once; a second refusal is the answer.
    calls.length = 0;
    stale = 2;
    await assert.rejects(api.request(route('PauseSession', { SessionId: 's' })), {
      code: 'Auth.Csrf',
      class: 'Forbidden',
      rejected: true,
    });
    assert.equal(calls.length, 3);
  } finally {
    globalThis.fetch = saved;
  }
});
test('a lost event stream is retried with capped exponential delay and never abandoned', async () => {
  const { reconnectDelay, RECONNECT_LIMIT_MS } = await import('../src/api.ts');
  assert.deepEqual(
    [1, 2, 3, 4, 8, 9, 40].map((n) => reconnectDelay(n)),
    [250, 500, 1000, 2000, RECONNECT_LIMIT_MS, RECONNECT_LIMIT_MS, RECONNECT_LIMIT_MS],
  );
  const saved = globalThis.fetch;
  let calls = 0;
  const abort = new AbortController();
  const api = new Api();
  api.reconnectInitialMs = 1;
  try {
    // Six failures in a row, half refused connections and half streams that end at once.
    globalThis.fetch = async () => {
      calls++;
      if (calls <= 3) throw TypeError('offline');
      if (calls <= 6) return stream([]);
      return stream([event(1)]);
    };
    await api.observe('s', '0', abort.signal, () => abort.abort());
    assert.equal(calls, 7);
  } finally {
    globalThis.fetch = saved;
  }
});
test('requests made while a reload runs collapse into one further run', async () => {
  const { coalesced } = await import('../src/app/coalesce.ts');
  let runs = 0,
    release;
  const errors = [];
  const request = coalesced(
    async () => {
      runs++;
      await new Promise((r) => (release = r));
      if (runs === 3) throw Error('failed');
    },
    (e) => errors.push(e.message),
  );
  for (let i = 0; i < 5; i++) request();
  assert.equal(runs, 1);
  release();
  await new Promise((r) => setImmediate(r));
  assert.equal(runs, 2);
  release();
  await new Promise((r) => setImmediate(r));
  assert.equal(runs, 2);
  request();
  assert.equal(runs, 3);
  release();
  await new Promise((r) => setImmediate(r));
  assert.deepEqual(errors, ['failed']);
  request();
  assert.equal(runs, 4);
  release();
});
test('a snapshot ahead of the stream hides only events it already contains', async () => {
  const { eventEffect } = await import('../src/app/events.ts');
  const at = (type, sequence = 5) => eventEffect({ Type: type, Sequence: String(sequence) }, '9');
  // Streamed text, job lists and session lists are not snapshot state.
  assert.equal(at('Model.Text'), 'delta');
  assert.equal(at('Model.Reasoning'), 'delta');
  assert.equal(at('Extension.Job.Output'), 'jobs');
  assert.equal(at('Run.State'), 'state');
  assert.equal(at('Session.State'), 'state');
  for (const type of [
    'Message.Committed',
    'Tool.Result',
    'Model.Usage',
    'Extension.Input.Queued',
    'Extension.SourceMemory.Loaded',
  ]) {
    assert.equal(at(type), 'none', type);
    assert.equal(at(type, 10), 'snapshot', type);
    assert.equal(eventEffect({ Type: type, Sequence: '5' }, undefined), 'snapshot', type);
  }
  assert.equal(at('Extension.Future.Thing', 10), 'none');
});
// Lets promise reactions and stream reads that are already due run; real time, so it works under mocked timers.
const settle = async () => {
  for (let turn = 0; turn < 5; turn++) await new Promise((resolve) => setImmediate(resolve));
};
// Advances mocked time one millisecond at a time, so a timer armed by an earlier one fires at its own instant.
const advance = async (context, milliseconds) => {
  for (let elapsed = 0; elapsed < milliseconds; elapsed++) {
    context.mock.timers.tick(1);
    await settle();
  }
};
test('a stream that opens and ends at once backs off until a frame arrives', async (context) => {
  context.mock.timers.enable({ apis: ['setTimeout'] });
  const saved = globalThis.fetch;
  const opened = [];
  let clock = 0;
  const abort = new AbortController();
  const keepAlive = () => new Response(': alive\n\n', { headers: { 'Content-Type': 'text/event-stream' } });
  try {
    // Four silent streams, then two that each deliver a keep-alive before ending, then an event.
    globalThis.fetch = async () => {
      opened.push(clock);
      if (opened.length <= 4) return stream([]);
      if (opened.length <= 6) return keepAlive();
      return stream([event(1)]);
    };
    const observation = new Api().observe('s', '0', abort.signal, () => abort.abort());
    await settle();
    while (opened.length < 7 && clock < 10000) {
      context.mock.timers.tick(1);
      clock++;
      await settle();
    }
    await observation;
  } finally {
    globalThis.fetch = saved;
  }
  assert.deepEqual(
    opened.slice(1).map((time, index) => time - opened[index]),
    [250, 500, 1000, 2000, 250, 250],
  );
});
test('a stream silent for thirty seconds is abandoned and reopened from the applied cursor', async (context) => {
  context.mock.timers.enable({ apis: ['setTimeout'] });
  const saved = globalThis.fetch;
  const paths = [];
  const applied = [];
  const abort = new AbortController();
  const encoder = new TextEncoder();
  let silent;
  let cancelled = false;
  try {
    globalThis.fetch = async (path) => {
      paths.push(path);
      if (paths.length > 1) return stream([event(2)]);
      // Delivers one event, then stays open without sending anything unless the test enqueues it.
      const body = new ReadableStream({
        start(controller) {
          silent = controller;
          controller.enqueue(encoder.encode(`id: s:1\ndata: ${JSON.stringify(event(1))}\n\n`));
        },
        cancel() {
          cancelled = true;
        },
      });
      return new Response(body, { headers: { 'Content-Type': 'text/event-stream' } });
    };
    const observation = new Api().observe('s', '0', abort.signal, (received) => {
      applied.push(received.Sequence);
      if (received.Sequence === '2') abort.abort();
    });
    await settle();
    assert.deepEqual(applied, ['1']);
    // A keep-alive after twenty seconds starts the thirty seconds again.
    await advance(context, 20000);
    silent.enqueue(encoder.encode(': keep-alive\n\n'));
    await settle();
    await advance(context, 29999);
    assert.equal(paths.length, 1, 'the stream is kept until the limit');
    assert.equal(cancelled, false);
    await advance(context, 1);
    assert.equal(cancelled, true, 'the silent stream is closed at the limit');
    assert.equal(paths.length, 1, 'reconnection waits for the first backoff delay');
    await advance(context, 249);
    assert.equal(paths.length, 1);
    await advance(context, 1);
    await observation;
  } finally {
    abort.abort();
    globalThis.fetch = saved;
  }
  assert.deepEqual(applied, ['1', '2']);
  assert.deepEqual(paths, ['/Api/V3/Sessions/s/Events?After=0', '/Api/V3/Sessions/s/Events?After=1']);
});
test('a lost browser session returns to the login form and keeps drafts and pending submissions', async () => {
  const { sessionLost } = await import('../src/app/events.ts');
  assert.equal(sessionLost(new Failure('Auth.Required', 'expired', true)), true);
  for (const other of [
    new Failure('Auth.Csrf', 'stale', true),
    new Failure('Auth.Origin', 'origin', true),
    new Failure('Connection.Failed', 'offline'),
    Error('Auth.Required'),
  ])
    assert.equal(sessionLost(other), false);
  // Signing in again builds client state for the same host and tab.
  const storage = new Memory();
  let state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'unsent text');
  const lost = new Submissions(state, exclusive, async () => {
    throw new Failure('Auth.Required', 'expired', true);
  });
  await assert.rejects(lost.send('s', { Input: 'first' }));
  await assert.rejects(
    new Submissions(state, exclusive, async () => {
      throw new Failure('Connection.Failed', 'lost');
    }).send('s', { Input: 'second' }),
  );
  const key = state.pending('s').key;
  state = new ClientState(storage, 'host', 'tab');
  assert.equal(state.draft('s'), 'unsent text');
  assert.equal(state.pending('s').key, key);
  assert.equal(state.pending('s').request.Input, 'second');
});
test('runtime fault codes have their own text in every language', async () => {
  const { translator, errorText } = await import('../src/l10n.ts');
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language),
      text = (code) => errorText(t, new Failure(code, 'fault'), '');
    assert.equal(text('Task.Panic'), t('taskError'));
    assert.equal(text('Task.Aborted'), t('taskError'));
    assert.equal(text('Model.GenerationTimeout'), t('modelGenerationTimeoutError'));
    assert.notEqual(text('Model.GenerationTimeout'), text('Model.Http'));
    assert.equal(text('Model.Http'), t('modelError'));
    assert.equal(text('Artifact.Corrupt'), t('storageError'));
    assert.equal(text('Run.InvalidTransition'), t('sessionError'));
  }
});
