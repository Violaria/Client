#!/usr/bin/env python3
"""Exercise approved workflow effects through local and remote Hosts."""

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
        is_node = any(m['role'] == 'user' and m['content'].startswith('Write agent.txt') for m in messages)
        if is_node:
            turns = sum(m['role'] == 'assistant' for m in messages)
            delta = (
                {'content': 'Saved marker: armillary-node-evidence'}
                if turns >= 1
                else {
                    'tool_calls': [
                        {
                            'index': 0,
                            'id': f'read-{turns}',
                            'type': 'function',
                            'function': {
                                'name': 'Write',
                                'arguments': json.dumps(
                                    {
                                        'path': 'agent.txt',
                                        'expectedVersion': 'missing',
                                        'content': 'armillary-node-evidence',
                                    }
                                ),
                            },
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
        with tempfile.TemporaryDirectory(prefix='effects-', dir=a.evidence) as tmp:
            root = Path(tmp)
            work = root / 'work'
            work.mkdir()
            (work / 'input.txt').write_text('armillary-node-evidence 星\n')
            cfg = root / 'host.json'
            host = None
            log = None
            cases = []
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
                'toolDescriptions': {'Write': 'Write a file with an expected version and an approved preview.'},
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
                        'content': 'Use the authorized Write tool exactly once with the supplied arguments, then return its result. Never retry a completed write.',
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
                                'agentWithEffects',
                                'Write agent.txt once with Write: expectedVersion=missing, content=armillary-node-evidence. Then reply armillary-node-evidence.',
                                {
                                    'model': 'reviewer',
                                    'prompt': 'reviewer',
                                    'tools': ['Write'],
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
                            node(
                                'write',
                                'toolWithEffects',
                                {
                                    'path': 'direct.txt',
                                    'expectedVersion': 'missing',
                                    'content': 'armillary-direct-evidence',
                                },
                                {'tool': 'Write'},
                            ),
                        ],
                        {'review': {'$step': 'review', 'pointer': ''}, 'write': {'$step': 'write', 'pointer': ''}},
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
                            'allowedTools': ['Write', 'StartJob', 'GetJob', 'CancelJob'],
                            'requireApproval': ['StartJob', 'Write'],
                        },
                        'budget': {'maxTurns': 8, 'maxOutputTokens': 8192, 'timeoutSeconds': 300},
                    },
                )

                def rows(sid, table):
                    assert table in ['runs', 'jobs', 'approvals', 'workflowApprovals']
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        db.row_factory = sqlite3.Row
                        return [
                            dict(r)
                            for r in db.execute(f'select * from {table} where sessionId=? order by rowid', (sid,))
                        ]

                for language in ['zh-Hans'] if a.modelEndpoint else ['en', 'zh-Hans', 'la']:
                    for name in ['agent.txt', 'direct.txt']:
                        (work / name).unlink(missing_ok=True)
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
                                and sum(r['state'] == 'pending' for r in rows(sid, 'workflowApprovals')) >= 1
                            ),
                            timeout=180,
                        )
                        jid = rows(sid, 'jobs')[0]['id']
                        for expected_path in ['write', 'review/agent']:
                            screen.until(
                                lambda: any(
                                    r['state'] == 'pending' and r['stepPath'] == expected_path
                                    for r in rows(sid, 'workflowApprovals')
                                ),
                                timeout=180,
                            )
                            approval = next(
                                r
                                for r in rows(sid, 'workflowApprovals')
                                if r['state'] == 'pending' and r['stepPath'] == expected_path
                            )
                            prepared = json.loads(approval['body'])
                            assert prepared['preview']['kind'] == 'fileChange'
                            screen.send(b'\x1b')
                            screen.drain(0.3)
                            screen.paste('/workflow activity ' + jid + ' ' + expected_path, shown=jid)
                            screen.drain(0.3)
                            screen.send(b'\x13')
                            screen.drain(0.8)
                            screen.send('a')
                            screen.drain(0.5)
                            screen.resize(135, 55)
                            screen.process.send_signal(signal.SIGWINCH)
                            screen.drain(0.5)
                            assert not (work / prepared['arguments']['path']).exists()
                            screen.send('a')
                            screen.until(
                                lambda: any(
                                    r['id'] == approval['id'] and r['state'] == 'approved'
                                    for r in rows(sid, 'workflowApprovals')
                                ),
                                timeout=10,
                            )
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
                        screen.paste('/workflow activity ' + jid + ' review/agent', shown=jid)
                        screen.drain(0.3)
                        screen.send(b'\x13')
                        screen.drain(0.8)
                        screen.resize(134, 54)
                        screen.process.send_signal(signal.SIGWINCH)
                        screen.drain(0.2)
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
                    assert len(items) == 3 and first['complete']
                    assert all(i['state'] == 'completed' for i in items)
                    tool = next(i for i in items if i['kind'] == 'tool')
                    assert (
                        tool['approval']['workflow']['jobId'] == jid
                        and tool['approval']['workflow']['stepPath'] == 'review/agent'
                    )
                    assert tool['result']['receipt']
                    direct = cli('workflow', 'activity', sid, jid, 'write')['items']
                    assert len(direct) == 1 and direct[0]['result']['receipt']
                    assert (work / 'agent.txt').read_text() == 'armillary-node-evidence'
                    assert (work / 'direct.txt').read_text() == 'armillary-direct-evidence'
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
                            'effectApprovedInActivityView': True,
                            'agentWriteConfirmed': True,
                            'directWriteConfirmed': True,
                            'transcriptVerified': True,
                            'terminalRestored': True,
                        }
                    )
                    print(mode, language, 'passed', flush=True)
                    cases.append(
                        {
                            'session': sid,
                            'job': jid,
                            'result': direct[0]['result'],
                            'sequence': direct[0]['sequence'],
                            'language': language,
                        }
                    )
                if not a.modelEndpoint:
                    # Seed the exact missing-result window in an isolated stopped fixture DB.
                    # Runtime tests separately exit a real process at this boundary after Write.
                    if host:
                        host.terminate()
                        host.wait(timeout=15)
                    selected = cases if mode == 'remote' else cases[-1:]
                    with sqlite3.connect(root / 'data/armillarium.sqlite3') as db:
                        for case in selected:
                            db.execute(
                                "update jobs set state='running',outcome=NULL,error=NULL where id=?", (case['job'],)
                            )
                            db.execute(
                                "update workflowSteps set state='interrupted',output=NULL where jobId=? and stepPath='write'",
                                (case['job'],),
                            )
                            db.execute(
                                "update workflowActivities set state='interrupted',result=NULL where jobId=? and stepPath='write'",
                                (case['job'],),
                            )
                    if mode == 'remote':
                        host = subprocess.Popen(
                            [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                        )
                        for _ in range(100):
                            try:
                                cli('session', 'list')
                                break
                            except AssertionError:
                                time.sleep(0.05)
                        else:
                            raise AssertionError('Fixture restart failed')
                    if mode == 'local':
                        case = selected[0]
                        sid = case['session']
                        jid = case['job']
                        request = root / 'investigation.json'
                        request.write_text(
                            json.dumps(
                                {'result': case['result'], 'note': 'Verified actual approved file and stored receipt'}
                            )
                        )
                        assert cli('job', 'get', sid, jid)['summary']['state'] == 'reconcileRequired'
                        screen = Screen(base + ['--lang', 'zh-Hans', 'session', 'open', sid], env)
                        try:
                            screen.until(lambda: sid.encode() in screen.output)
                            screen.drain(0.3)
                            screen.paste(
                                '/workflow reconcile ' + jid + ' ' + case['sequence'] + ' ' + str(request), shown=jid
                            )
                            screen.drain(0.3)
                            screen.send(b'\x13')
                            screen.until(lambda: rows(sid, 'jobs')[0]['state'] == 'interrupted')
                            screen.drain(0.3)
                            screen.finish()
                        finally:
                            (a.evidence / 'local-reconcile.ansi').write_bytes(screen.output)
                            screen.close()
                        (work / 'direct.txt').write_text('later external edit')
                        cli('workflow', 'resume', sid, jid)
                        assert cli('job', 'get', sid, jid)['summary']['state'] == 'completed'
                        assert (work / 'direct.txt').read_text() == 'later external edit'
                        reports.append(
                            {
                                'mode': 'local',
                                'terminalInvestigation': True,
                                'explicitResume': True,
                                'noEffectReplay': True,
                                'passed': True,
                            }
                        )
                    elif a.browser:
                        cases_file = root / 'investigations.json'
                        cases_file.write_text(json.dumps(cases))
                        subprocess.run(
                            ['node', str(ROOT / 'tools/testWorkflowEffectsBrowser.mjs')],
                            env={
                                **os.environ,
                                'CAP_TEST_URL': url,
                                'CAP_TEST_TOKEN': str(token),
                                'CAP_TEST_EVIDENCE': str(a.evidence),
                                'FLOW_TEST_CASES': str(cases_file),
                                'FLOW_TEST_WORKSPACE': str(work),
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
(a.evidence / 'effects-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
