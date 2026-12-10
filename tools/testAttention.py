#!/usr/bin/env python3
"""Acceptance of the attention view through the CLI in both Host modes.

Both modes: completed, failed and interrupted Runs appear, an interruption survives a restart, the projection equals
the one durable state derives after every step, and seen state persists for the principal across clients. With
--serverBinary the remote Host also shows an approval appearing and clearing, a second client's stream receiving the
seen removal, grant filtering between principals, and many Sessions.
"""

import argparse, http.server, json, os, signal, socket, sqlite3, subprocess, tempfile, threading, time, urllib.request
import uuid
from pathlib import Path

import serverKey

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, default=Path(__file__).resolve().parents[1] / 'target/debug/armillary')
parser.add_argument('--serverBinary', type=Path)
parser.add_argument('--sessions', type=int, default=300, help='Sessions of the many-Sessions check')
parser.add_argument('--evidence', type=Path)
args = parser.parse_args()
binary = args.binary.resolve()
slow = threading.Event()
release = threading.Event()


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        last = body['messages'][-1]
        finish = 'stop'
        if last['role'] == 'tool':
            delta = {'content': last['content']}
        elif last['content'] == 'fail':
            self.send_response(400)
            self.send_header('Content-Type', 'application/json')
            self.end_headers()
            self.wfile.write(b'{"error":{"message":"fixture refusal"}}')
            return
        elif last['content'] == 'slow':
            slow.set()
            release.wait(60)
            delta = {'content': 'finished'}
        elif last['content'] == 'go':
            delta = {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'read-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {'name': 'Read', 'arguments': '{"path":"value.txt"}'},
                    }
                ]
            }
            finish = 'tool_calls'
        else:
            delta = {'content': 'done'}
        frame = json.dumps({'choices': [{'index': 0, 'delta': delta, 'finish_reason': finish}]})
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(f'data: {frame}\n\ndata: [DONE]\n\n'.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass


def until(check, what, timeout=20):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = check()
        if value:
            return value
        time.sleep(0.05)
    raise AssertionError('Timed out: ' + what)


model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
results = []
try:
    for mode in ['local'] + (['remote'] if args.serverBinary else []):
        slow.clear()
        release.clear()
        with tempfile.TemporaryDirectory(prefix='armillary-attention-') as temp:
            root = Path(temp)
            for name in ['work', 'other']:
                (root / name).mkdir()
            proof = 'attention-proof-' + uuid.uuid4().hex
            (root / 'work/value.txt').write_text(proof)
            env = {**os.environ, 'XDG_CONFIG_HOME': str(root / 'settings'), 'XDG_STATE_HOME': str(root / 'state')}
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(root / 'work'), 'other': str(root / 'other')},
                'secrets': {},
                'workers': [],
                'readDescription': 'Read workspace text',
            }
            host = None
            report = {'mode': mode}
            try:
                if mode == 'local':
                    cfg = root / 'host.json'
                    cfg.write_text(json.dumps(config))
                    base = [str(binary), '--local', str(cfg)]
                else:
                    with socket.socket() as sock:
                        sock.bind(('127.0.0.1', 0))
                        port = sock.getsockname()[1]
                    origin = f'http://127.0.0.1:{port}'
                    key = root / 'owner.key'
                    config.update(bind=f'127.0.0.1:{port}', allowLan=False, browserKeyFile=str(root / 'browser.key'))
                    cfg = root / 'server.json'
                    cfg.write_text(json.dumps(config))
                    serverKey.issue(args.serverBinary, cfg, key)
                    log = (root / 'server.log').open('w')

                    def start():
                        process = subprocess.Popen(
                            [str(args.serverBinary), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                        )

                        def ready():
                            if process.poll() is not None:
                                raise AssertionError((root / 'server.log').read_text())
                            try:
                                health = urllib.request.Request(
                                    origin + '/api/v2/health',
                                    headers={
                                        'Authorization': 'Bearer ' + key.read_text().strip(),
                                        'Armillary-Protocol': '2.0',
                                    },
                                )
                                with urllib.request.urlopen(health, timeout=1) as response:
                                    return json.load(response)['storageReady']
                            except OSError:
                                return False

                        until(ready, 'server readiness')
                        return process

                    host = start()
                    base = [str(binary), '--server', origin, '--keyFile', str(key)]

                def cli(*command, keyFile=None, check=True):
                    prefix = base if keyFile is None else [str(binary), '--server', origin, '--keyFile', str(keyFile)]
                    output = subprocess.run(
                        prefix + ['--json', *command], env=env, capture_output=True, text=True, timeout=60
                    )
                    if check:
                        assert output.returncode == 0, output.stdout + output.stderr
                    if output.returncode != 0 or not output.stdout.strip():
                        return None
                    # A command that follows events prints one JSON line per event.
                    try:
                        return json.loads(output.stdout)
                    except json.JSONDecodeError:
                        return json.loads(output.stdout.strip().splitlines()[-1])

                def publish(kind, body):
                    path = root / (kind + '.json')
                    path.write_text(json.dumps(body))
                    cli('config', 'publish', kind, '--file', str(path))

                publish(
                    'instances',
                    {
                        'id': 'local',
                        'revision': 1,
                        'driver': 'vLLM',
                        'endpoint': f'http://127.0.0.1:{model.server_port}',
                        'resourceGroup': 'fixture',
                        'maxConcurrency': 8,
                        'parameters': {'contextMeter': 'utf8Estimate'},
                    },
                )
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'local', 'revision': 1},
                        'providerModel': 'fixture',
                        'contextTokens': 32768,
                        'maxOutputTokens': 1024,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'approval',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {'allowedTools': ['Read'], 'requireApproval': ['Read']},
                        'budget': {'maxTurns': 4, 'maxOutputTokens': 4096, 'timeoutSeconds': 60},
                    },
                )

                def session(workspace='work'):
                    return cli('session', 'create', '--recipe', 'approval', '--workspace', workspace)['id']

                def items(keyFile=None):
                    return cli('attention', 'list', keyFile=keyFile)['items']

                def of(listed, session):
                    return [
                        (item['kind'], item['reason']) for item in listed if item['subject'].get('sessionId') == session
                    ]

                def consistent():
                    """The projection holds exactly the items durable state derives."""
                    with sqlite3.connect(f'file:{root}/data/armillarium.sqlite3?mode=ro', uri=True) as db:
                        query = 'SELECT sourceKind, sourceId, kind, reason FROM {} {} SELECT sourceKind, sourceId, kind, reason FROM {}'
                        for left, right in [
                            ('attentionDesired', 'attentionItems'),
                            ('attentionItems', 'attentionDesired'),
                        ]:
                            assert db.execute(query.format(left, 'EXCEPT', right)).fetchall() == [], (left, right)

                # A completed and a failed Run appear as outcomes.
                completed, failed, interrupted = session(), session(), session()
                cli('run', 'start', completed, 'quick')
                cli('run', 'start', failed, 'fail', check=False)
                listed = items()
                assert of(listed, completed) == [('completed', 'run.completed')], listed
                assert of(listed, failed) == [('failed', 'run.failed')], listed
                consistent()

                # A Run cut off by its Host's end is an interruption once the Host is back.
                if mode == 'local':
                    owner = subprocess.Popen(
                        base + ['--json', 'run', 'start', interrupted, 'slow'], env=env, stdout=subprocess.DEVNULL
                    )
                    until(slow.is_set, 'the slow reply')
                    owner.send_signal(signal.SIGTERM)
                    owner.wait(timeout=20)
                else:
                    cli('run', 'start', interrupted, 'slow', '--detach')
                    until(slow.is_set, 'the slow reply')
                    host.kill()
                    host.wait()
                    host = start()
                release.set()
                listed = until(
                    lambda: (lambda value: value if of(value, interrupted) else None)(items()), 'interruption'
                )
                assert of(listed, interrupted) == [('interrupted', 'run.interrupted')], listed
                consistent()

                # Seen by the principal in one client, the outcome is gone for it in every later one.
                sequence = next(i for i in listed if i['subject'].get('sessionId') == completed)['sessionSequence']
                watcher = None
                if mode == 'remote':
                    cursor = cli('attention', 'list')['cursor']
                    watcher = subprocess.Popen(
                        base + ['--json', 'attention', 'watch', '--after', cursor],
                        env=env,
                        stdout=subprocess.PIPE,
                        text=True,
                    )
                cli('attention', 'seen', completed, sequence)
                assert of(items(), completed) == []
                if watcher:
                    event = json.loads(watcher.stdout.readline())
                    assert event['kind'] == 'attention.removed' and event['itemId'].startswith('run:'), event
                    report['seenFollowsToAnotherClient'] = True
                consistent()
                report.update(completed=True, failed=True, interruptedAfterRestart=True, projectionEqualsDerived=True)

                if mode == 'remote':
                    # An approval appears for the waiting Run and clears with its decision; the watcher sees both.
                    waiting = session()
                    cli('run', 'start', waiting, 'go', '--detach')
                    approval = until(
                        lambda: [
                            i for i in items() if i['kind'] == 'approval' and i['subject']['sessionId'] == waiting
                        ],
                        'the approval',
                    )[0]
                    event = json.loads(watcher.stdout.readline())
                    assert event['kind'] == 'attention.upserted' and event['itemId'] == approval['id'], event
                    snapshot = cli('session', 'get', waiting)
                    pending = next(a for a in snapshot['approvals'] if a['status'] == 'pending')
                    digest = ['--digest', pending['preview']['digest']] if 'preview' in pending else []
                    cli('approval', 'decide', pending['id'], 'approve', *digest)
                    until(lambda: of(items(), waiting) == [('completed', 'run.completed')], 'the completion')
                    consistent()
                    watcher.kill()
                    report['approvalAppearsAndClears'] = True

                    # Grants: a principal sees the Sessions of the workspaces it may reach.
                    elsewhere = session('other')
                    cli('run', 'start', elsewhere, 'quick')
                    keys = {}
                    for principal, workspaces in [('member', 'work'), ('outsider', 'other')]:
                        cli(
                            'principal',
                            'create',
                            principal,
                            '--name',
                            principal,
                            '--scope',
                            'sessions:read',
                            '--workspaces',
                            workspaces,
                            '--recipes',
                            'all',
                            '--models',
                            'all',
                        )
                        issued = cli('key', 'create', principal, '--name', 'device')
                        keys[principal] = root / f'{principal}.key'
                        keys[principal].write_text(issued['secret'])
                        keys[principal].chmod(0o600)
                    reached = {i['subject'].get('sessionId') for i in items(keys['member'])}
                    assert waiting in reached and elsewhere not in reached, reached
                    assert {i['subject'].get('sessionId') for i in items(keys['outsider'])} == {elsewhere}
                    # The owner's seen mark is the owner's alone.
                    assert of(items(keys['member']), completed) == [('completed', 'run.completed')]
                    report['grantFiltering'] = True

                    # Many Sessions: each finished Run is an item; the whole list reads in pages.
                    headers = {
                        'Authorization': 'Bearer ' + key.read_text().strip(),
                        'Armillary-Protocol': '2.0',
                        'Content-Type': 'application/json',
                    }

                    def api(path, body=None, extra=None):
                        request = urllib.request.Request(
                            origin + path,
                            data=None if body is None else json.dumps(body).encode(),
                            headers={**headers, **(extra or {})},
                            method='GET' if body is None else 'POST',
                        )
                        with urllib.request.urlopen(request, timeout=30) as response:
                            return json.load(response)

                    many = [
                        api('/api/v2/sessions', {'recipe': {'id': 'approval', 'revision': 1}, 'workspaceId': 'work'})[
                            'id'
                        ]
                        for _ in range(args.sessions)
                    ]
                    for sid in many:
                        api(f'/api/v2/sessions/{sid}/runs', {'input': 'quick'}, {'Idempotency-Key': str(uuid.uuid4())})

                    def listAll():
                        found, after = [], None
                        while True:
                            page = api('/api/v2/attention' + (f'?after={after}' if after else ''))
                            found += page['items']
                            after = page.get('next')
                            if not after:
                                return found

                    until(
                        lambda: {i['subject']['sessionId'] for i in listAll()} >= set(many), 'every Run finished', 300
                    )
                    start_time = time.monotonic()
                    listed = listAll()
                    elapsed = time.monotonic() - start_time
                    consistent()
                    report['manySessions'] = {
                        'sessions': len(many),
                        'items': len(listed),
                        'listSeconds': round(elapsed, 3),
                    }
                    assert elapsed < 5, elapsed
                results.append({**report, 'passed': True})
            finally:
                release.set()
                if host:
                    host.terminate()
                    host.wait(timeout=10)
                    log.close()
finally:
    release.set()
    model.shutdown()
    model.server_close()
if args.evidence:
    args.evidence.mkdir(parents=True, exist_ok=True)
    (args.evidence / 'attention-acceptance.json').write_text(json.dumps(results, ensure_ascii=False, indent=2) + '\n')
print(json.dumps(results, ensure_ascii=False, indent=2))
