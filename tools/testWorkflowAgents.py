#!/usr/bin/env python3
"""Exercise node-local Agent and tool activity through local and remote Hosts."""

import argparse, hashlib, http.server, json, os, re, signal, socket, sqlite3, subprocess, tempfile, threading, time, uuid, urllib.request
from pathlib import Path
import serverKey
from ptyTerminal import Screen

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, default=ROOT / 'target/debug/armillary')
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
p.add_argument('--modelEndpoint')
p.add_argument('--model', default='fixture')
p.add_argument('--keyFile', type=Path)
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = body['messages']
        last = messages[-1]
        is_node = any(m['role'] == 'user' and m['content'].startswith('Read input.txt') for m in messages)
        if is_node:
            turns = sum(m['role'] == 'assistant' for m in messages)
            delta = (
                {'content': 'Saved marker: armillary-node-evidence'}
                if turns >= 5
                else {
                    'tool_calls': [
                        {
                            'index': 0,
                            'id': f'read-{turns}',
                            'type': 'function',
                            'function': {'name': 'Read', 'arguments': '{"path":"input.txt"}'},
                        }
                    ]
                }
            )
        else:
            delta = (
                {'content': 'Submitted.'}
                if last['role'] == 'tool'
                else {
                    'tool_calls': [
                        {
                            'index': 0,
                            'id': uuid.uuid4().hex,
                            'type': 'function',
                            'function': {
                                'name': 'StartJob',
                                'arguments': json.dumps(
                                    {'kind': 'escapement', 'input': {'workflow': 'main', 'input': {}}}
                                ),
                            },
                        }
                    ]
                }
            )
        data = (
            'data: '
            + json.dumps(
                {
                    'choices': [
                        {'index': 0, 'delta': delta, 'finish_reason': 'tool_calls' if 'tool_calls' in delta else 'stop'}
                    ]
                }
            )
            + '\n\ndata: '
            + json.dumps({'choices': [], 'usage': {'completion_tokens': 7}})
            + '\n\ndata: [DONE]\n\n'
        ).encode()
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass


fixture = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Fixture)
threading.Thread(target=fixture.serve_forever, daemon=True).start()
endpoint = f'http://127.0.0.1:{fixture.server_port}'
reports = []


def node(name, kind, input, config):
    return {
        'id': name,
        'kind': kind,
        'input': input,
        'config': config,
        'dependsOn': [],
        'timeoutSeconds': 180,
        'maxAttempts': 2,
    }


def flow(name, nodes, output):
    return {
        'id': name,
        'revision': 1,
        'inputSchema': {'type': 'object'},
        'outputSchema': {},
        'nodes': nodes,
        'output': output,
        'maxConcurrent': 2,
        'timeoutSeconds': 300,
    }


try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='agents-', dir=a.evidence) as tmp:
            root = Path(tmp)
            work = root / 'work'
            work.mkdir()
            (work / 'input.txt').write_text('armillary-node-evidence 星\n')
            cfg = root / 'host.json'
            host = None
            log = None
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(work)},
                'secrets': {'brain': str(a.keyFile.resolve())} if a.keyFile else {},
                'workers': [],
                'jobs': {
                    'workflowDescription': 'Submit escapement using workflow alias and input. The entire pinned plan requires approval.',
                    'maxConcurrent': 2,
                    'maxActivePerSession': 4,
                    'descriptions': {
                        'StartJob': 'Submit a Job.',
                        'GetJob': 'Read a Job.',
                        'CancelJob': 'Cancel a Job.',
                    },
                },
            }
            if mode == 'local':
                base = [str(a.binary.resolve()), '--local', str(cfg)]
            else:
                with socket.socket() as sock:
                    sock.bind(('127.0.0.1', 0))
                    port = sock.getsockname()[1]
                token = root / 'token'
                url = f'http://127.0.0.1:{port}'
                config.update(
                    bind=f'127.0.0.1:{port}',
                    browserKeyFile=str(root / 'browser.key'),
                    allowLan=False,
                    allowedOrigins=[],
                    webDirectory=str(ROOT / 'dist/web'),
                )
                base = [str(a.binary.resolve()), '--server', url, '--keyFile', str(token)]
            cfg.write_text(json.dumps(config))
            cfg.chmod(0o600)
            try:
                if mode == 'remote':
                    log = (a.evidence / 'server.log').open('w')
                    serverKey.issue(a.serverBinary.resolve(), cfg, token)
                    host = subprocess.Popen(
                        [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    for _ in range(150):
                        assert host.poll() is None, 'Server stopped'
                        try:
                            request = urllib.request.Request(
                                url + '/api/v2/health',
                                headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '2.0'},
                            )
                            with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                                request, timeout=1
                            ) as response:
                                assert json.load(response)['storageReady']
                                break
                        except Exception:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Readiness timeout')

                def cli(*args):
                    result = subprocess.run(
                        base + ['--json', *args], env=env, capture_output=True, text=True, timeout=240
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    return json.loads(result.stdout)

                def publish(kind, value):
                    file = root / 'publish.json'
                    file.write_text(json.dumps(value))
                    return cli('config', 'publish', kind, '--file', str(file))

                for name in ['brain', 'reviewer']:
                    instance = {
                        'id': name,
                        'revision': 1,
                        'driver': 'vLLM',
                        'endpoint': a.modelEndpoint or endpoint,
                        'resourceGroup': 'brain' if a.modelEndpoint else name,
                        'maxConcurrency': 1,
                        'parameters': {'contextMeter': 'utf8Estimate'},
                    }
                    if a.keyFile:
                        instance['secretRef'] = 'brain'
                    publish('instances', instance)
                    publish(
                        'bindings',
                        {
                            'id': name,
                            'revision': 1,
                            'instance': {'id': name, 'revision': 1},
                            'providerModel': a.model,
                            'contextTokens': 65536,
                            'maxOutputTokens': 2048,
                            'capabilities': ['chat'],
                            'parameters': {},
                            'recipe': {'version': '1', 'profile': 'agent'},
                        },
                    )
                publish(
                    'prompts',
                    {
                        'id': 'reviewer',
                        'revision': 1,
                        'content': 'Use the authorized Read tool to inspect the requested file. Return its marker exactly.',
                        'variables': [],
                    },
                )
                publish(
                    'workflows',
                    flow(
                        'review',
                        [
                            node(
                                'agent',
                                'agent',
                                'Read input.txt once with Read and return its exact marker.',
                                {
                                    'model': 'reviewer',
                                    'prompt': 'reviewer',
                                    'tools': ['Read'],
                                    'maxTurns': 8,
                                    'maxOutputTokens': 8192,
                                    'maxTokensPerTurn': 2048,
                                },
                            )
                        ],
                        {'$step': 'agent', 'pointer': ''},
                    ),
                )
                publish(
                    'workflows',
                    flow(
                        'main',
                        [
                            node('review', 'subflow', {}, {'workflow': 'review'}),
                            node('read', 'tool', {'path': 'input.txt'}, {'tool': 'Read'}),
                        ],
                        {'review': {'$step': 'review', 'pointer': ''}, 'read': {'$step': 'read', 'pointer': ''}},
                    ),
                )
                publish(
                    'recipes',
                    {
                        'id': 'agents',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'modelBindings': {'reviewer': {'id': 'reviewer', 'revision': 1}},
                        'workflowBindings': {x: {'id': x, 'revision': 1} for x in ['main', 'review']},
                        'prompts': {
                            'system': {'mode': 'none'},
                            'reviewer': {'mode': 'reference', 'reference': {'id': 'reviewer', 'revision': 1}},
                        },
                        'permissions': {
                            'allowedTools': ['Read', 'StartJob', 'GetJob', 'CancelJob'],
                            'requireApproval': ['StartJob'],
                        },
                        'budget': {'maxTurns': 8, 'maxOutputTokens': 8192, 'timeoutSeconds': 300},
                    },
                )

                def rows(sid, table):
                    assert table in ['runs', 'jobs', 'approvals']
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        db.row_factory = sqlite3.Row
                        return [
                            dict(r)
                            for r in db.execute(f'select * from {table} where sessionId=? order by rowid', (sid,))
                        ]

                for language in ['zh-Hans'] if a.modelEndpoint else ['en', 'zh-Hans', 'la']:
                    sid = cli('session', 'create', '--recipe', 'agents', '--workspace', 'work')['id']
                    before = cli('session', 'get', sid)['configSnapshot']
                    screen = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                    try:
                        screen.until(lambda: sid.encode() in screen.output)
                        screen.drain(0.4)
                        screen.paste(
                            'Call StartJob exactly once with {"kind":"escapement","input":{"workflow":"main","input":{}}}. After acceptance acknowledge it; do not poll or retry.'
                        )
                        screen.drain(0.4)
                        screen.send(b'\x13')
                        screen.until(lambda: any(r['state'] == 'pending' for r in rows(sid, 'approvals')), timeout=180)
                        approval = json.loads(
                            next(r for r in rows(sid, 'approvals') if r['state'] == 'pending')['body']
                        )
                        assert 'review/agent' in approval['preview']['job']['prepared']['nodeDependencies']
                        screen.drain(0.4)
                        screen.send(b'\x1b[17~')
                        screen.drain(0.4)
                        screen.send('a')
                        screen.until(
                            lambda: (
                                rows(sid, 'jobs')
                                and rows(sid, 'jobs')[0]['state'] in ['completed', 'failed', 'cancelled', 'interrupted']
                            ),
                            timeout=240,
                        )
                        assert rows(sid, 'jobs')[0]['state'] == 'completed', rows(sid, 'jobs')
                        jid = rows(sid, 'jobs')[0]['id']
                        screen.until(lambda: rows(sid, 'runs')[-1]['state'] == 'completed', timeout=90)
                        screen.send(b'\x1b')
                        screen.drain(0.3)
                        screen.paste('/workflow activity ' + jid + ' review/agent')
                        screen.drain(0.3)
                        screen.send(b'\x13')
                        screen.drain(0.8)
                        screen.resize(135, 55)
                        screen.process.send_signal(signal.SIGWINCH)
                        label = {'en': 'Node activity', 'zh-Hans': '节点活动', 'la': 'Actiones nodi'}[language]
                        screen.until(
                            lambda: (
                                re.sub(r'\s', '', label)
                                in re.sub(
                                    r'\s',
                                    '',
                                    re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', screen.output.decode(errors='replace')),
                                )
                            )
                        )
                        screen.drain(0.6)
                        if not a.modelEndpoint:
                            screen.send('n')
                            screen.drain(0.5)
                        screen.send('r')
                        screen.drain(0.5)
                        screen.send(b'\x1b')
                        screen.finish()
                    finally:
                        (a.evidence / f'{mode}-{language}.ansi').write_bytes(screen.output)
                        screen.close()
                    view = cli('job', 'get', sid, jid)
                    step = next(s for s in view['workflowSteps'] if s.get('stepPath') == 'review/agent')
                    assert 'armillary-node-evidence' in step['output']['text']
                    assert len(view['workflowSteps']) == 3
                    first = cli('workflow', 'activity', sid, jid, 'review/agent')
                    items = first['items']
                    if not a.modelEndpoint:
                        assert len(items) == 8 and not first['complete']
                        last = cli('workflow', 'activity', sid, jid, 'review/agent', '--after', first['nextCursor'])
                        assert len(last['items']) == 3 and last['complete']
                        items += last['items']
                    assert all(i['stepPath'] == 'review/agent' and i['state'] == 'completed' for i in items)
                    assert any(i['kind'] == 'tool' for i in items)
                    assert len(cli('workflow', 'activity', sid, jid, 'read')['items']) == 1
                    ref = step['output']['artifacts'][0]
                    file = root / f'transcript-{language}.json'
                    cli('artifact', 'export', sid, ref['id'], '--file', str(file))
                    assert hashlib.sha256(file.read_bytes()).hexdigest() == ref['sha256']
                    assert 'armillary-node-evidence' in file.read_text()
                    assert cli('session', 'get', sid)['configSnapshot'] == before
                    reports.append(
                        {
                            'mode': mode,
                            'language': language,
                            'realModel': bool(a.modelEndpoint),
                            'passed': True,
                            'nestedPath': 'review/agent',
                            'activityCount': len(items),
                            'auxiliaryModelPinned': True,
                            'readToolExecuted': True,
                            'transcriptVerified': True,
                            'terminalRestored': True,
                        }
                    )
                    print(mode, language, 'passed', flush=True)
                    if a.browser and mode == 'remote' and language == 'la':
                        subprocess.run(
                            ['node', str(ROOT / 'tools/testWorkflowAgentsBrowser.mjs')],
                            env={
                                **os.environ,
                                'CAP_TEST_URL': url,
                                'CAP_TEST_TOKEN': str(token),
                                'CAP_TEST_SESSION': sid,
                                'CAP_TEST_EVIDENCE': str(a.evidence),
                                'FLOW_TEST_JOB': jid,
                            },
                            check=True,
                        )
            finally:
                if host:
                    host.terminate()
                    host.wait(timeout=15)
                    log.close()
finally:
    fixture.shutdown()
    fixture.server_close()
(a.evidence / 'agents-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
