#!/usr/bin/env python3
"""Session Agent acceptance through both Hosts with a loopback model and optional browser."""

import argparse, http.server, json, os, socket, subprocess, tempfile, threading, time, uuid, urllib.request
from pathlib import Path
import serverKey

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, default=ROOT / 'target/debug/armillary')
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)
BUDGET = {'maxTurns': 4, 'maxOutputTokens': 512, 'maxTokensPerTurn': 128, 'timeoutSeconds': 60}


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        last = body['messages'][-1]
        if last['role'] == 'tool':
            delta = {'content': 'Confirmed: ' + last['content']}
        else:
            delta = {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'read-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {'name': 'Read', 'arguments': '{"path":"proof.txt"}'},
                    }
                ]
            }
        stream = (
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
            self.wfile.write(stream)
        except (BrokenPipeError, ConnectionResetError):
            pass


model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
reports = []
try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix='agents-', dir=a.evidence) as temp:
            root = Path(temp)
            work = root / 'work'
            work.mkdir()
            proof = 'agent-proof-' + uuid.uuid4().hex
            (work / 'proof.txt').write_text(proof)
            env = {**os.environ, 'XDG_CONFIG_HOME': str(root / 'settings'), 'XDG_STATE_HOME': str(root / 'state')}
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(work)},
                'readDescription': 'Read relative workspace text.',
            }
            cfg = root / 'host.json'
            host = None
            log = None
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
                    for _ in range(300):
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
                        except OSError:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Readiness timeout')

                def cli(*args):
                    result = subprocess.run(
                        base + ['--json', *args], env=env, capture_output=True, text=True, timeout=120
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    values = []
                    text = result.stdout.lstrip()
                    decoder = json.JSONDecoder()
                    while text:
                        value, end = decoder.raw_decode(text)
                        values.append(value)
                        text = text[end:].lstrip()
                    return values

                def publish(kind, body):
                    path = root / 'publish.json'
                    path.write_text(json.dumps(body))
                    cli('config', 'publish', kind, '--file', str(path))

                publish(
                    'instances',
                    {
                        'id': 'fixture',
                        'revision': 1,
                        'driver': 'vLLM',
                        'endpoint': f'http://127.0.0.1:{model.server_port}',
                        'resourceGroup': 'fixture',
                        'maxConcurrency': 2,
                        'parameters': {'contextMeter': 'utf8Estimate'},
                    },
                )
                publish(
                    'bindings',
                    {
                        'id': 'esmeralda',
                        'revision': 1,
                        'instance': {'id': 'fixture', 'revision': 1},
                        'providerModel': 'fixture',
                        'contextTokens': 32768,
                        'maxOutputTokens': 1024,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                publish(
                    'agents',
                    {
                        'id': 'fileHelper',
                        'revision': 1,
                        'modelBinding': {'id': 'esmeralda', 'revision': 1},
                        'prompt': {'mode': 'none'},
                        'tools': ['Read'],
                        'delegates': [],
                        'budget': BUDGET,
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'sessionAgents',
                        'revision': 1,
                        'modelBinding': {'id': 'esmeralda', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {'allowedTools': ['Read'], 'requireApproval': []},
                        'budget': {'maxTurns': 8, 'maxOutputTokens': 4096, 'timeoutSeconds': 120},
                        'agents': {
                            'bindings': {'helper': {'id': 'fileHelper', 'revision': 1}},
                            'maxAgents': 4,
                            'maxActiveExecutions': 2,
                            'maxDepth': 2,
                            'maxExecutions': 8,
                            'maxInboxMessages': 8,
                            'maxInboxBytes': 16384,
                            'maxTranscriptBytes': 65536,
                        },
                    },
                )
                sid = cli('session', 'create', '--recipe', 'sessionAgents', '--workspace', 'work')[0]['id']
                frozen = cli('session', 'get', sid)[0]['configSnapshot']
                start = root / 'start.json'
                start.write_text(
                    json.dumps(
                        {
                            'agent': 'helper',
                            'input': 'Read proof.txt and report its content.',
                            'origin': {'kind': 'host'},
                            'contextMode': 'empty',
                            'mode': 'background',
                            'budget': BUDGET,
                        }
                    )
                )
                cli('agent', 'start', sid, '--file', str(start))
                for _ in range(400):
                    agents = cli('agent', 'list', sid)[0]['items']
                    if agents and agents[0].get('execution', {}).get('state') == 'completed':
                        break
                    time.sleep(0.05)
                else:
                    raise AssertionError('Agent execution did not complete: ' + json.dumps(agents))
                assert len(agents) == 1, agents
                agent = agents[0]['identity']['id']
                executions = cli('agent', 'executions', sid, agent)[0]['items']
                assert [execution['state'] for execution in executions] == ['completed'], executions
                execution = executions[0]['id']
                activities = cli('agent', 'activities', sid, agent, execution)[0]
                assert any(proof in json.dumps(entry) for entry in activities['items']), activities
                transcript = cli('agent', 'transcript', sid, agent, execution)[0]
                answer = transcript['items'][-1]
                assert answer['role'] == 'assistant' and proof in answer['blocks'][0]['text'], transcript
                # The child's private history stays out of the main conversation.
                snapshot = cli('session', 'get', sid)[0]
                assert proof not in json.dumps(snapshot['messages'])
                assert snapshot['configSnapshot'] == frozen
                reports.append(
                    {
                        'mode': mode,
                        'passed': True,
                        'backgroundExecutionCompleted': True,
                        'activityAndTranscript': True,
                        'privateHistory': True,
                        'frozenSnapshot': True,
                    }
                )
                print(mode, 'passed', flush=True)
                if a.browser and mode == 'remote':
                    subprocess.run(
                        ['node', str(ROOT / 'tools/testSessionAgentsBrowser.mjs')],
                        env={
                            **os.environ,
                            'AGENT_TEST_URL': url,
                            'AGENT_TEST_TOKEN': str(token),
                            'AGENT_TEST_SESSION': sid,
                            'AGENT_TEST_EVIDENCE': str(a.evidence),
                        },
                        check=True,
                    )
            finally:
                if host:
                    host.terminate()
                    host.wait(timeout=15)
                    log.close()
finally:
    model.shutdown()
    model.server_close()
(a.evidence / 'agents-acceptance.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2) + '\n')
