#!/usr/bin/env python3
"""Exercise search and approved commands through embedded/HTTP Hosts and clients."""

import argparse, hashlib, http.server, json, os, re, signal, socket, sqlite3, subprocess, tempfile, threading, time, uuid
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
PROOF = 'Armillary 星月 ē'


def script(task):
    suffix = '; printf diagnostic >&2; exit 7' if task['action'] == 'nonzero' else ''
    if task['action'] == 'timeout':
        suffix = '; sleep 10'
    return 'printf ' + "'" + PROOF + "' > " + task['path'] + '; printf verified' + suffix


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
            name = 'Glob'
            arguments = {'pattern': '*.txt'}
        elif len(results) == 1:
            name = 'Grep'
            arguments = {'pattern': 'SEARCH_TOKEN', 'glob': '*.txt'}
        elif len(results) == 2:
            name = 'Exec'
            arguments = {'program': 'bash', 'arguments': ['-c', script(task)]}
            if task['action'] == 'timeout':
                arguments['timeoutSeconds'] = 1
        else:
            name = None
        delta = (
            {'content': 'done'}
            if name is None
            else {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'tool-' + uuid.uuid4().hex,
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


def executable(path):
    return {'path': path, 'sha256': hashlib.sha256(Path(path).read_bytes()).hexdigest()}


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
        with tempfile.TemporaryDirectory(prefix='search-exec-', dir=a.evidence) as tmp:
            root = Path(tmp)
            workspace = root / 'work'
            workspace.mkdir()
            (workspace / 'source.txt').write_text('SEARCH_TOKEN 星月 ē\n')
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            execution = {
                'driver': 'bubblewrap',
                'launcher': executable('/usr/bin/bwrap'),
                'programs': {'bash': executable('/usr/bin/bash')},
                'description': 'Execute an approved registered program with arguments array, optional relative cwd and timeoutSeconds. Use bash with arguments ["-c", "script"] for a shell. Network and interactive stdin are disabled. Workspace is writable.',
                'timeoutSeconds': 20,
                'outputLimitBytes': 4096,
            }
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(workspace)},
                'secrets': {'model': str(a.keyFile.resolve())} if a.keyFile else {},
                'workers': [],
                'readDescription': 'Read relative workspace text.',
                'toolDescriptions': {
                    'Glob': 'Find paths by glob pattern, optional path. Check truncated/skipped.',
                    'Grep': 'Find matching UTF-8 lines by regular expression pattern, optional path/glob. Check truncated/skipped.',
                },
                'execution': execution,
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
                    r = subprocess.run(
                        base + ['--json'] + list(command), env=env, capture_output=True, text=True, timeout=20
                    )
                    assert r.returncode == 0, r.stdout + r.stderr
                    return json.loads(r.stdout)

                def publish(kind, body):
                    path = root / (kind + '.json')
                    path.write_text(json.dumps(body))
                    cli('config', 'publish', kind, '--file', str(path))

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
                        'id': 'tools',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {'allowedTools': ['Glob', 'Grep', 'Exec'], 'requireApproval': ['Exec']},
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
                    actions = ['approve'] if a.modelEndpoint else ['approve', 'nonzero', 'deny', 'timeout']
                    for action in actions:
                        sid = cli('session', 'create', '--recipe', 'tools', '--workspace', 'work')['id']
                        terminal = Screen(base + ['--lang', lang, 'session', 'open', sid], env)
                        path = lang + '-' + action + '.txt'
                        approved = set()
                        seen = set()
                        try:
                            terminal.until(lambda: sid.encode() in terminal.output)
                            terminal.resize(125, 50)
                            terminal.process.send_signal(signal.SIGWINCH)
                            terminal.drain(0.3)
                            task = {'action': action, 'path': path}
                            prompt = (
                                json.dumps(task)
                                if not a.modelEndpoint
                                else f'Use Glob to find *.txt files, then Grep for SEARCH_TOKEN. After both searches succeed use Exec with program bash, arguments ["-c", {json.dumps(script(task), ensure_ascii=False)}]. Execute this exact script once; do not add other commands or retry. Then say done.'
                            )
                            terminal.paste(prompt)
                            terminal.until(lambda: path.encode() in terminal.output)
                            terminal.drain(0.5)
                            terminal.send(b'\x13')
                            end = time.monotonic() + 300
                            submitted = time.monotonic()
                            while time.monotonic() < end:
                                terminal.drain(0.1)
                                snap = snapshot(sid)
                                assert snap['runs'] or time.monotonic() - submitted < 15, (
                                    'Explicit send was not accepted'
                                )
                                for approval in snap['approvals']:
                                    if approval['status'] != 'pending' or approval['id'] in approved:
                                        continue
                                    call = approval['call']
                                    preview = call['preview']
                                    assert call['name'] == 'Exec' and preview['kind'] == 'command'
                                    assert preview['command']['network'] == 'disabled' and preview['command'][
                                        'arguments'
                                    ] == ['-c', script(task)], preview
                                    if approval['id'] not in seen:
                                        assert not (workspace / path).exists()
                                        terminal.drain(0.4)
                                        terminal.send(b'\x1b[17~')
                                        terminal.drain(0.2)
                                        terminal.resize(126, 50)
                                        terminal.process.send_signal(signal.SIGWINCH)
                                        terminal.drain(0.4)
                                        text = re.sub(
                                            r'\x1b\[[0-?]*[ -/]*[@-~]', '', terminal.output.decode(errors='replace')
                                        )
                                        assert 'bubblewrap' in text and '/usr/bin/bash' in text, (
                                            'Command preview not visible'
                                        )
                                        assert preview['digest'] in text, 'Preview digest not visible'
                                        seen.add(approval['id'])
                                    terminal.send('d' if action == 'deny' else 'a')
                                    terminal.drain(0.2)
                                    if next(v for v in snapshot(sid)['approvals'] if v['id'] == approval['id'])[
                                        'status'
                                    ] in ['approved', 'denied']:
                                        approved.add(approval['id'])
                                if snap['runs'] and snap['runs'][-1]['state'] in [
                                    'completed',
                                    'failed',
                                    'cancelled',
                                    'interrupted',
                                    'reconcileRequired',
                                ]:
                                    break
                            assert snap['runs'][-1]['state'] == (
                                'reconcileRequired' if action == 'timeout' else 'completed'
                            ), snap['runs']
                            assert (
                                not (workspace / path).exists()
                                if action == 'deny'
                                else (workspace / path).read_text() == PROOF
                            )
                            results = [
                                b['toolResult']
                                for m in snap['messages']
                                for b in m['blocks']
                                if b['kind'] == 'toolResult'
                            ]
                            for name in ['Glob', 'Grep']:
                                result = next(r for r in results if r['name'] == name)
                                assert not result['isError'] and result['content']['results'], result
                            if action != 'timeout':
                                result = next(r for r in results if r['name'] == 'Exec')
                                assert result['isError'] == (action != 'approve')
                                if action == 'deny':
                                    assert 'receipt' not in result
                                else:
                                    receipt = result['receipt']['command']
                                    assert receipt['exitCode'] == (7 if action == 'nonzero' else 0)
                                    assert receipt['stdout'] == 'verified'
                                    assert receipt['preview'] == preview
                            else:
                                assert not any(r['name'] == 'Exec' for r in results)
                            terminal.drain(0.4)
                            terminal.finish()
                            print(mode, lang, action, 'passed', flush=True)
                            reports.append(
                                {
                                    'mode': mode,
                                    'language': lang,
                                    'model': a.model,
                                    'action': action,
                                    'passed': True,
                                    'previewVisible': True,
                                    'digestChecked': True,
                                    'terminalRestored': True,
                                }
                            )
                        finally:
                            (a.evidence / (mode + '-' + lang + '-' + action + '.ansi')).write_bytes(terminal.output)
                            terminal.close()
                if a.browser and mode == 'remote':
                    subprocess.run(
                        ['node', str(ROOT / 'tools/testCommandBrowser.mjs')],
                        env={
                            **os.environ,
                            'EXEC_TEST_URL': url,
                            'EXEC_TEST_TOKEN': str(token),
                            'EXEC_TEST_WORKSPACE': str(workspace),
                            'EXEC_TEST_EVIDENCE': str(a.evidence),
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
(a.evidence / 'search-exec-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
print(json.dumps(reports, ensure_ascii=False, indent=2))
