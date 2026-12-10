#!/usr/bin/env python3
"""Exercise the built embedded CLI against a loopback model and isolated data."""

import argparse, http.server, json, os, pty, select, signal, subprocess, tempfile, threading, time, uuid
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, default=Path(__file__).resolve().parents[1] / 'target/debug/armillary')
args = parser.parse_args()
binary = args.binary.resolve()
started = threading.Event()
requests = []


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(body)
        last = body['messages'][-1]
        if last['content'] == 'slow':
            started.set()
            time.sleep(20)
        if last['role'] == 'tool':
            delta = {'content': last['content']}
            finish = 'stop'
        elif last['content'] == 'slow':
            delta = {'content': 'done'}
            finish = 'stop'
        else:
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
        stream = (
            'data: '
            + json.dumps({'choices': [{'index': 0, 'delta': delta, 'finish_reason': finish}]})
            + '\n\ndata: '
            + json.dumps({'choices': [], 'usage': {'completion_tokens': 8, 'prompt_tokens': 20}})
            + '\n\ndata: [DONE]\n\n'
        )
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(stream.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory(prefix='armillary-local-') as temp:
    root = Path(temp)
    workspace = root / 'work'
    workspace.mkdir()
    (workspace / 'value.txt').write_text('private-fixture-' + uuid.uuid4().hex)
    env = {**os.environ, 'XDG_CONFIG_HOME': str(root / 'settings'), 'XDG_STATE_HOME': str(root / 'state')}
    cfg = root / 'host.json'
    cfg.write_text(
        json.dumps(
            {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(workspace)},
                'readDescription': 'Read workspace text',
            }
        )
    )
    base = [str(binary), '--lang', 'en', '--local', str(cfg)]

    def invoke(*command, ok=True):
        result = subprocess.run(base + ['--json'] + list(command), env=env, capture_output=True, text=True, timeout=12)
        assert (result.returncode == 0) == ok, (command, result.stdout, result.stderr)
        values = []
        remaining = result.stdout.strip()
        decoder = json.JSONDecoder()
        while remaining:
            value, end = decoder.raw_decode(remaining)
            values.append(value)
            remaining = remaining[end:].lstrip()
        return values

    def publish(kind, body):
        file = root / (kind + '.json')
        file.write_text(json.dumps(body))
        invoke('config', 'publish', kind, '--file', str(file))

    publish(
        'instances',
        {
            'id': 'local',
            'revision': 1,
            'driver': 'vLLM',
            'endpoint': f'http://127.0.0.1:{server.server_port}',
            'resourceGroup': 'fixture',
            'maxConcurrency': 2,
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
    for approval in [False, True]:
        publish(
            'recipes',
            {
                'id': 'approval' if approval else 'free',
                'revision': 1,
                'modelBinding': {'id': 'brain', 'revision': 1},
                'prompts': {'system': {'mode': 'none'}},
                'permissions': {'allowedTools': ['Read'], 'requireApproval': ['Read'] if approval else []},
                'budget': {'maxTurns': 4, 'maxOutputTokens': 4096, 'timeoutSeconds': 40},
            },
        )

    def session(recipe='free'):
        return invoke('session', 'create', '--recipe', recipe, '--workspace', 'work')[0]['id']

    sid = session()
    events = invoke('run', 'start', sid, 'read', '--key', 'same')
    assert any(e.get('type') == 'tool.result' and 'private-fixture-' in json.dumps(e) for e in events)
    assert invoke('run', 'start', sid, 'read', '--key', 'same')[0]['state'] == 'completed'
    assert (
        invoke('run', 'start', sid, 'changed', '--key', 'same', ok=False)[0]['error']['code'] == 'idempotency.conflict'
    )
    before = len(requests)
    assert invoke('run', 'start', sid, 'read', '--detach', ok=False)[0]['error']['code'] == 'argument.localDetach'
    conflict = subprocess.run(
        base + ['--server', 'http://127.0.0.1:1', 'session', 'list'], env=env, capture_output=True, timeout=5
    )
    assert conflict.returncode == 2
    assert len(requests) == before
    # Exclusive ownership and bounded stop while a model request is running.
    started.clear()
    slow = session()
    process = subprocess.Popen(
        base + ['--json', 'run', 'start', slow, 'slow'],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        assert started.wait(5)
        assert invoke('session', 'list', ok=False)[0]['error']['code'] == 'server.dataInUse'
        process.send_signal(signal.SIGTERM)
        process.communicate(timeout=7)
        assert process.returncode == 0
    finally:
        if process.poll() is None:
            process.kill()
            process.communicate()
    snap = invoke('session', 'get', slow)[0]
    assert 'interrupted' in json.dumps(snap)
    # A headless approval cannot be delegated to another exclusive Host process.
    headless = session('approval')
    error = invoke('run', 'start', headless, 'read', ok=False)[-1]
    assert error['error']['code'] == 'approval.localInteractiveRequired'
    assert 'private-fixture-' not in json.dumps(invoke('session', 'get', headless))
    # A real terminal can approve or deny; SIGINT during stdin must not hang shutdown.
    for decision in ['y', 'n', 'interrupt']:
        approved = session('approval')
        master, slave = pty.openpty()
        proc = subprocess.Popen(
            base + ['run', 'start', approved, 'read'], env=env, stdin=slave, stdout=slave, stderr=slave
        )
        os.close(slave)
        output = b''
        deadline = time.monotonic() + 10
        answered = False
        try:
            while proc.poll() is None and time.monotonic() < deadline:
                ready, _, _ = select.select([master], [], [], 0.1)
                if ready:
                    try:
                        output += os.read(master, 65536)
                    except OSError:
                        break
                if not answered and b'any other answer denies.' in output:
                    answered = True
                    if decision == 'interrupt':
                        proc.send_signal(signal.SIGINT)
                    else:
                        os.write(master, (decision + '\n').encode())
            proc.wait(timeout=7)
            assert answered and proc.returncode == 0, (decision, output.decode(errors='replace'))
        finally:
            os.close(master)
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        snapshot = json.dumps(invoke('session', 'get', approved))
        assert ('private-fixture-' in snapshot) == (decision == 'y'), decision
        if decision == 'interrupt':
            assert 'interrupted' in snapshot
    # Selection is scoped to a stable Host identity, never borrowed by a second Host.
    settings = json.loads((root / 'settings/armillary/client.json').read_text())
    assert len(settings['selectedSessions']) == 1
    other = root / 'other.json'
    other.write_text(json.dumps({'dataDir': str(root / 'other'), 'workspaces': {}}))
    previous = base[:]
    base[base.index(str(cfg))] = str(other)
    assert invoke('session', 'get', ok=False)[0]['error']['code'] == 'argument.session'
    base[:] = previous
    assert invoke('session', 'get')[0]['session']['id'] == approved
    assert all(all(m['role'] != 'system' for m in r['messages']) for r in requests)
server.shutdown()
print(
    'PASS: embedded Read, idempotency, mode conflicts, scoped selection, exclusive ownership, headless/terminal approval and bounded signal shutdown.'
)
