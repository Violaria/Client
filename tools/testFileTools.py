#!/usr/bin/env python3
"""Versioned file tools through real local/HTTP Hosts and interactive clients.
The default model is deterministic. --modelEndpoint selects a real model;
all mutations still occur inside fresh temporary workspaces.
"""

import signal, re, argparse, hashlib, http.server, json, os, socket, sqlite3, subprocess, tempfile, threading, time, uuid
from pathlib import Path
import serverKey
from ptyTerminal import Screen

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, default=ROOT / 'target/release/armillary')
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
p.add_argument('--modelEndpoint')
p.add_argument('--model', default='fixture')
p.add_argument('--keyFile', type=Path)
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)
BEFORE = 'Armillary 星月 ē'
AFTER = 'Armillary 星环 ē'
DESCRIPTIONS = {
    'InspectFile': 'Read the complete UTF-8 text and opaque version of a relative workspace file (128 KiB maximum). A missing file returns version missing. Inspect before Write/Edit.',
    'Write': 'Create or replace a UTF-8 text file. Supply content and expectedVersion from InspectFile; use missing only for a new file. Parent directory must exist. A change preview requires user approval.',
    'Edit': 'Replace exact oldText with newText in a UTF-8 file. expectedVersion must be the opaque version returned by InspectFile. oldText must match exactly once unless replaceAll is true. User approves the preview.',
}


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = body['messages']
        index = max(i for i, m in enumerate(messages) if m['role'] == 'user')
        task = json.loads(messages[index]['content'])
        results = [json.loads(m['content']) for m in messages[index + 1 :] if m['role'] == 'tool']
        if not results:
            name = 'InspectFile'
            arguments = {'path': task['path']}
        elif len(results) == 1:
            name = 'Write' if task['action'] == 'create' else 'Edit'
            arguments = {'path': task['path'], 'expectedVersion': results[0]['version']}
            arguments.update({'content': BEFORE} if name == 'Write' else {'oldText': '星月', 'newText': '星环'})
        else:
            name = None
        delta = (
            {'content': 'done'}
            if name is None
            else {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'file-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {'name': name, 'arguments': json.dumps(arguments, ensure_ascii=False)},
                    }
                ]
            }
        )
        stream = (
            'data: '
            + json.dumps(
                {'choices': [{'index': 0, 'delta': delta, 'finish_reason': 'stop' if name is None else 'tool_calls'}]}
            )
            + '\n\ndata: [DONE]\n\n'
        )
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(stream.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass


model = None
if not a.modelEndpoint:
    model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
    threading.Thread(target=model.serve_forever, daemon=True).start()
    endpoint = f'http://127.0.0.1:{model.server_port}'
else:
    endpoint = a.modelEndpoint
reports = []
try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='file-tools-', dir=a.evidence) as tmp:
            root = Path(tmp)
            workspace = root / 'work'
            workspace.mkdir()
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(workspace)},
                'secrets': {'model': str(a.keyFile.resolve())} if a.keyFile else {},
                'workers': [],
                'readDescription': 'Read relative workspace text.',
                'toolDescriptions': DESCRIPTIONS,
            }
            host = None
            try:
                if mode == 'local':
                    cfg = root / 'host.json'
                    base = [str(a.binary.resolve()), '--local', str(cfg)]
                else:
                    with socket.socket() as sock:
                        sock.bind(('127.0.0.1', 0))
                        port = sock.getsockname()[1]
                    token = root / 'token'
                    url = f'http://127.0.0.1:{port}'
                    config.update(
                        bind=f'127.0.0.1:{port}',
                        allowLan=False,
                        browserKeyFile=str(root / 'browser.key'),
                        allowedOrigins=[],
                        webDirectory=str(ROOT / 'dist/web'),
                    )
                    cfg = root / 'server.json'
                    base = [str(a.binary.resolve()), '--server', url, '--keyFile', str(token)]
                cfg.write_text(json.dumps(config))
                cfg.chmod(0o600)
                if mode == 'remote':
                    log = (root / 'server.log').open('w')
                    serverKey.issue(a.serverBinary.resolve(), cfg, token)
                    host = subprocess.Popen(
                        [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    for _ in range(100):
                        if host.poll() is not None:
                            raise AssertionError((root / 'server.log').read_text())
                        try:
                            import urllib.request

                            urllib.request.urlopen(url + '/health', timeout=1)
                            break
                        except Exception:
                            time.sleep(0.05)

                def cli(*command):
                    result = subprocess.run(
                        base + ['--json'] + list(command), env=env, capture_output=True, text=True, timeout=20
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    return json.loads(result.stdout)

                def publish(kind, body):
                    file = root / (kind + '.json')
                    file.write_text(json.dumps(body))
                    cli('config', 'publish', kind, '--file', str(file))

                instance = {
                    'id': 'model',
                    'revision': 1,
                    'driver': 'vLLM',
                    'endpoint': endpoint,
                    'resourceGroup': 'fixture',
                    'maxConcurrency': 1,
                    'parameters': {'contextMeter': 'utf8Estimate'},
                }
                if a.keyFile:
                    instance['secretRef'] = 'model'
                publish('instances', instance)
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'model', 'revision': 1},
                        'providerModel': a.model,
                        'contextTokens': 32768,
                        'maxOutputTokens': 2048,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'files',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {
                            'allowedTools': ['InspectFile', 'Write', 'Edit'],
                            'requireApproval': ['Write', 'Edit'],
                        },
                        'budget': {'maxTurns': 12, 'maxOutputTokens': 16384, 'timeoutSeconds': 300},
                    },
                )

                def snapshot(sid):
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        return {
                            'runs': [
                                {'id': r[0], 'state': r[1]}
                                for r in db.execute(
                                    'select id,state from runs where sessionId=? order by createdAt,id', (sid,)
                                )
                            ],
                            'approvals': [
                                {'id': r[0], 'call': json.loads(r[1]), 'status': r[2]}
                                for r in db.execute('select id,body,state from approvals where sessionId=?', (sid,))
                            ],
                            'messages': [
                                json.loads(r[0])
                                for r in db.execute(
                                    'select body from messages where sessionId=? order by ordinal', (sid,)
                                )
                            ],
                        }

                for lang in ['zh-Hans'] if a.modelEndpoint else ['en', 'zh-Hans', 'la']:
                    sid = cli('session', 'create', '--recipe', 'files', '--workspace', 'work')['id']
                    s = Screen(base + ['--lang', lang, 'session', 'open', sid], env)
                    path = lang + '.txt'
                    approved = set()
                    seen = set()
                    mutated = set()
                    try:
                        s.until(lambda: sid.encode() in s.output)
                        s.drain(0.3)
                        actions = ['create', 'edit'] if a.modelEndpoint else ['create', 'edit', 'stale', 'deny']
                        for action in actions:
                            if action in ['stale', 'deny']:
                                (workspace / path).write_text(BEFORE)
                            if not a.modelEndpoint:
                                prompt = json.dumps({'action': action, 'path': path})
                            elif action == 'create':
                                prompt = f'Use InspectFile to check {path}, then use Write to create it with these exact UTF-8 contents with no trailing newline: {json.dumps(BEFORE, ensure_ascii=False)}. Use the returned version. Do not add other content. Complete the tool call, then say done.'
                            else:
                                prompt = f'Use InspectFile to get the current version of {path}, then use Edit to replace exactly 星月 with 星环. Keep everything else unchanged. Complete the tool call, then say done.'
                            prior = {r['id'] for r in snapshot(sid)['runs']}
                            s.paste(prompt)
                            s.drain(0.25)
                            s.send(b'\x13')
                            end = time.monotonic() + 300
                            while time.monotonic() < end:
                                s.drain(0.1)
                                snap = snapshot(sid)
                                for approval in snap['approvals']:
                                    if approval['status'] != 'pending' or approval['id'] in approved:
                                        continue
                                    call = approval['call']
                                    preview = call['preview']
                                    change = preview['fileChange']
                                    assert call['name'] in ['Write', 'Edit'] and call['arguments']['path'] == path
                                    assert (
                                        change['afterSha256']
                                        == hashlib.sha256(
                                            (BEFORE if action == 'create' else AFTER).encode()
                                        ).hexdigest()
                                    ), change
                                    if approval['id'] not in seen:
                                        assert (
                                            not (workspace / path).exists()
                                            if action == 'create'
                                            else (workspace / path).read_text() == BEFORE
                                        )
                                        s.drain(0.4)
                                        s.send(b'\x1b[17~')
                                        s.drain(0.2)
                                        s.resize(120 + len(seen) % 2, 45)
                                        s.process.send_signal(signal.SIGWINCH)
                                        s.drain(0.3)
                                        assert ('+Armillary' + ('星月' if action == 'create' else '星环')) in re.sub(
                                            r'\s+',
                                            '',
                                            re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', s.output.decode(errors='replace')),
                                        ), 'File diff was not rendered'
                                        seen.add(approval['id'])
                                    if action == 'stale' and approval['id'] not in mutated:
                                        (workspace / path).write_text('external edit\n')
                                        mutated.add(approval['id'])
                                    s.send('d' if action == 'deny' else 'a')
                                    s.drain(0.2)
                                    confirmed = next(v for v in snapshot(sid)['approvals'] if v['id'] == approval['id'])
                                    if confirmed['status'] in ['approved', 'denied']:
                                        approved.add(approval['id'])
                                runs = [r for r in snap['runs'] if r['id'] not in prior]
                                if runs and runs[-1]['state'] in [
                                    'completed',
                                    'failed',
                                    'cancelled',
                                    'interrupted',
                                    'reconcileRequired',
                                ]:
                                    break
                            assert runs and runs[-1]['state'] == 'completed', snap['runs']
                            expected = (
                                BEFORE
                                if action in ['create', 'deny']
                                else AFTER
                                if action == 'edit'
                                else 'external edit\n'
                            )
                            assert (workspace / path).read_text() == expected, (mode, lang, action, snap)
                            results = [
                                b['toolResult']
                                for m in snap['messages']
                                for b in m['blocks']
                                if b['kind'] == 'toolResult' and b['toolResult']['name'] in ['Write', 'Edit']
                            ]
                            result = results[-1]
                            assert result['isError'] == (action in ['stale', 'deny']), result
                            if action in ['create', 'edit']:
                                receipt = result['receipt']['fileChange']
                                assert (
                                    receipt['preview']['fileChange']['afterSha256']
                                    == hashlib.sha256(expected.encode()).hexdigest()
                                )
                                assert len(receipt['afterVersion']) == 64
                            else:
                                assert 'receipt' not in result
                        s.drain(0.5)
                        s.finish()
                        reports.append(
                            {
                                'mode': mode,
                                'language': lang,
                                'model': a.model,
                                'actions': actions,
                                'passed': True,
                                'previewVisible': True,
                                'receiptChecked': True,
                                'terminalRestored': True,
                            }
                        )
                    finally:
                        (a.evidence / (mode + '-' + lang + '.ansi')).write_bytes(s.output)
                        s.close()
                if a.browser and mode == 'remote':
                    subprocess.run(
                        ['node', str(ROOT / 'tools/testFileBrowser.mjs')],
                        env={
                            **os.environ,
                            'FILE_TEST_URL': url,
                            'FILE_TEST_TOKEN': str(token),
                            'FILE_TEST_WORKSPACE': str(workspace),
                            'FILE_TEST_EVIDENCE': str(a.evidence),
                        },
                        check=True,
                    )
            finally:
                if host:
                    host.terminate()
                    host.wait(timeout=10)
                    log.close()
finally:
    if model:
        model.shutdown()
        model.server_close()
(a.evidence / 'file-tools-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
print(json.dumps(reports, ensure_ascii=False, indent=2))
