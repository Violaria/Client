#!/usr/bin/env python3
"""Exercise gateway clients against isolated embedded/HTTP Hosts and a loopback provider."""

import argparse
import http.server
import json
import os
from pathlib import Path
import serverKey
import socket
import subprocess
import tempfile
import threading
import time
import urllib.request
from ptyTerminal import Screen

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)
seen = []


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        assert self.path == '/v1/models'
        seen.append(self.headers.get('Authorization'))
        body = json.dumps({'data': [{'id': 'fixture'}]}).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        assert self.path == '/v1/chat/completions'
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        seen.append(self.headers.get('Authorization'))
        result = (
            'data: '
            + json.dumps(
                {'choices': [{'index': 0, 'delta': {'content': 'gateway ' + body['model']}, 'finish_reason': 'stop'}]}
            )
            + '\n\ndata: [DONE]\n\n'
        ).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.send_header('Content-Length', str(len(result)))
        self.end_headers()
        self.wfile.write(result)


provider = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Provider)
threading.Thread(target=provider.serve_forever, daemon=True).start()
reports = []
try:
    for mode in ['local', 'remote']:
        with tempfile.TemporaryDirectory(prefix=f'gateway-{mode}-', dir=a.evidence) as tmp:
            root = Path(tmp).resolve()
            work = root / 'work'
            work.mkdir()
            env = {**os.environ, 'XDG_CONFIG_HOME': str(root / 'config'), 'XDG_STATE_HOME': str(root / 'state')}
            config = {'dataDir': str(root / 'data'), 'workspaces': {'work': str(work)}}
            cfg = root / 'host.json'
            process = None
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
                    log = (a.evidence / 'gateway-server.log').open('w')
                    serverKey.issue(a.serverBinary.resolve(), cfg, token)
                    process = subprocess.Popen(
                        [str(a.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    for _ in range(200):
                        assert process.poll() is None, 'Isolated server stopped'
                        try:
                            req = urllib.request.Request(
                                url + '/api/v2/health',
                                headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '2.0'},
                            )
                            with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                                req, timeout=1
                            ) as response:
                                assert json.load(response)['storageReady']
                            break
                        except OSError:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Readiness timeout')

                def cli(*args, allowed_error=None, noun='gateway'):
                    result = subprocess.run(
                        base + ['--json', noun] + list(args), env=env, capture_output=True, text=True, timeout=30
                    )
                    if (
                        result.returncode
                        and allowed_error
                        and json.loads(result.stdout).get('error', {}).get('code') == allowed_error
                    ):
                        return json.loads(result.stdout)
                    assert result.returncode == 0, result.stdout + result.stderr
                    assert 'private-old-key' not in result.stdout + result.stderr
                    assert 'private-new-key' not in result.stdout + result.stderr
                    return json.loads(result.stdout)

                def publish(kind, body):
                    path = root / 'configuration.json'
                    path.write_text(json.dumps(body))
                    return cli('publish', kind, '--file', str(path), noun='config')

                reference = 'managed:test'
                assert cli('get', reference, noun='credential')['revision'] == 0
                old = root / 'old-key'
                new = root / 'new-key'
                for path, value in [(old, 'private-old-key'), (new, 'private-new-key')]:
                    path.write_text(value)
                    path.chmod(0o600)

                def write(path, expected, operation):
                    return cli(
                        'set',
                        reference,
                        '--expected',
                        str(expected),
                        '--operation',
                        operation,
                        '--file',
                        str(path),
                        noun='credential',
                    )

                write(old, 0, 'create')
                for index, key in enumerate(['private-old-key', 'private-new-key']):
                    if index:
                        write(new, 1, 'rotate')
                        receipt = write(old, 0, 'create')
                        assert receipt['appliedRevision'] == 1 and receipt['status']['revision'] == 2
                    name = f'account{index}'
                    publish(
                        'instances',
                        {
                            'id': name,
                            'revision': 1,
                            'driver': 'vLLM',
                            'endpoint': f'http://127.0.0.1:{provider.server_port}',
                            'secretRef': reference,
                            'resourceGroup': 'test',
                            'maxConcurrency': 1,
                            'parameters': {'contextMeter': 'utf8Estimate'},
                        },
                    )
                    publish(
                        'instancePolicies',
                        {
                            'id': name,
                            'revision': 1,
                            'instance': {'id': name, 'revision': 1},
                            'enabled': True,
                            'locality': 'local',
                            'probe': {'enabled': True, 'intervalSeconds': 60},
                        },
                    )
                    assert cli('status', name)['ready']
                    cli('probe', name, allowed_error='gateway.probeInterval')
                    for _ in range(100):
                        if seen and seen[-1] == 'Bearer ' + key:
                            break
                        time.sleep(0.05)
                    assert seen[-1] == 'Bearer ' + key
                    assert cli('health', name)['lastProbeOk']
                instances = cli('list', 'instances', noun='config')
                assert [instance['id'] for instance in instances] == ['account0', 'account1']
                usage = cli('usage', '--from', '0', '--until', '9007199254740991')['items']
                confirmed = {
                    row['attempt']['decision']['target']['instance']['id']
                    for row in usage
                    if row['attempt']['state'] == 'settled'
                }
                assert confirmed == {'account0', 'account1'}, [
                    (row['attempt']['state'], row['attempt'].get('errorCode')) for row in usage
                ]
                for index in range(2):
                    publish(
                        'bindings',
                        {
                            'id': f'brain-{index}',
                            'revision': 1,
                            'instance': {'id': f'account{index}', 'revision': 1},
                            'providerModel': f'brain-{index}',
                            'contextTokens': 8192 * (index + 1),
                            'maxOutputTokens': 128,
                            'capabilities': ['chat'],
                            'parameters': {},
                            'recipe': {'version': '1', 'profile': 'agent'},
                        },
                    )
                publish(
                    'policies',
                    {
                        'id': 'session-policy',
                        'revision': 1,
                        'maximumLocality': 'local',
                        'retry': {'maxAttempts': 1, 'allowFallback': False},
                        'maxQueueMs': 1000,
                        'maxQueued': 16,
                    },
                )
                publish(
                    'routes',
                    {
                        'id': 'sessionRoute',
                        'revision': 1,
                        'enabled': True,
                        'aliases': [],
                        'strategy': 'roundRobin',
                        'policy': {'id': 'session-policy', 'revision': 1},
                        'requirements': {'capabilities': ['chat'], 'profiles': [], 'continuationFormats': []},
                        'candidates': [
                            {
                                'id': f'brain-{i}',
                                'target': {'kind': 'model', 'reference': {'id': f'brain-{i}', 'revision': 1}},
                                'weight': 1,
                                'priority': 0,
                            }
                            for i in range(2)
                        ],
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'routed',
                        'revision': 1,
                        'modelBinding': {'id': 'brain-0', 'revision': 1},
                        'modelRoutes': [
                            {
                                'modelBinding': {'id': 'brain-0', 'revision': 1},
                                'route': {'id': 'sessionRoute', 'revision': 1},
                            }
                        ],
                        'prompts': {'system': {'mode': 'none'}},
                        'permissions': {'allowedTools': [], 'requireApproval': []},
                        'budget': {'maxTurns': 4, 'maxOutputTokens': 512, 'timeoutSeconds': 30},
                    },
                )

                def app(*args):
                    result = subprocess.run(
                        base + ['--json'] + list(args), env=env, capture_output=True, text=True, timeout=30
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    output = result.stdout.lstrip()
                    values = []
                    decoder = json.JSONDecoder()
                    while output:
                        value, end = decoder.raw_decode(output)
                        values.append(value)
                        output = output[end:].lstrip()
                    return values

                # A native reply continues only on the binding that produced it. The route therefore
                # alternates between first turns of separate Sessions, and a later turn stays with
                # its origin even when the rotation offers the other candidate first.
                sessions = [
                    app('session', 'create', '--recipe', 'routed', '--workspace', 'work')[0]['id'] for _ in range(2)
                ]
                for i, session in enumerate(sessions):
                    app('run', 'start', session, f'hello {i}', '--key', f'turn-{i}')
                app('run', 'start', sessions[1], 'hello again', '--key', 'turn-again')
                sid = sessions[0]
                records = cli('usage', '--from', '0', '--until', '9007199254740991')['items']
                generations = [row for row in records if row['call']['consumer'] == 'deferent.generate']
                assert [row['attempt']['decision']['target']['instance']['id'] for row in generations] == [
                    'account0',
                    'account1',
                    'account1',
                ]
                assert [row['attempt']['decision']['selectionOrdinal'] for row in generations] == [0, 1, 2]
                assert generations[2]['attempt']['decision']['candidates'] == [
                    {'candidateId': 'brain-0', 'state': 'rejected', 'reason': 'continuation'},
                    {'candidateId': 'brain-1', 'state': 'selected'},
                ]
                assert all(
                    row['attempt']['state'] == 'settled' and row['attempt']['decision'].get('selectionId')
                    for row in generations
                )
                # CLI and terminal share readable views in all three locales.
                for language in ['en', 'zh-Hans', 'la']:
                    labels = dict(
                        line.split(' = ', 1)
                        for line in (ROOT / 'locales' / language / 'messages.ftl').read_text().splitlines()
                        if ' = ' in line
                    )
                    arguments = [
                        'usage',
                        '--from',
                        '0',
                        '--until',
                        '9007199254740991',
                        '--instance',
                        'account0',
                        '--consumer',
                        'deferent.generate',
                        '--call',
                        generations[0]['call']['callId'],
                        '--state',
                        'settled',
                        '--limit',
                        '1',
                    ]
                    result = subprocess.run(
                        base + ['--lang', language, 'gateway'] + arguments,
                        env=env,
                        capture_output=True,
                        text=True,
                        timeout=30,
                    )
                    assert result.returncode == 0, result.stdout + result.stderr
                    for expected in [
                        labels['gatewayUsageNote'],
                        labels['gatewayUsageQuantities'],
                        labels['gatewayUsageUnresolved'],
                        'account0@1',
                        generations[0]['call']['callId'],
                    ]:
                        assert expected in result.stdout, (language, expected, result.stdout)
                    (a.evidence / f'usage-{mode}-{language}.txt').write_text(result.stdout)
                    screen = Screen(base + ['--lang', language, 'session', 'open', sid], env)
                    try:
                        screen.until(lambda: sid.encode() in screen.output)
                        screen.drain(0.7)
                        screen.paste(
                            '/gateway usage 0 9007199254740991 0 --instance account0 --consumer deferent.generate --limit 1'
                        )
                        screen.drain(0.5)
                        screen.send(b'\x1b[15~')
                        screen.until(lambda: b'account0@1' in screen.output)
                        screen.send(b'\x1b[6~')
                        screen.send(b'\x1b[6~')
                        (a.evidence / f'usage-{mode}-{language}.ansi').write_bytes(screen.output)
                        screen.send(b'\x1b')
                        screen.finish()
                    finally:
                        screen.close()
                if mode == 'remote' and a.browser:
                    subprocess.run(
                        ['node', str(ROOT / 'tools/testGatewayBrowser.mjs')],
                        env={
                            **env,
                            'GATEWAY_TEST_URL': url,
                            'GATEWAY_TEST_TOKEN': str(token),
                            'GATEWAY_TEST_EVIDENCE': str(a.evidence.resolve()),
                        },
                        check=True,
                    )
                reports.append(
                    {
                        'mode': mode,
                        'nativeHeaderRotation': True,
                        'oldReplayDoesNotRollback': True,
                        'privateOutput': True,
                        'boundedManagement': True,
                        'sessionRouteExecution': True,
                    }
                )
            finally:
                if process:
                    process.terminate()
                    try:
                        process.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                if log:
                    log.close()
finally:
    provider.shutdown()
(a.evidence / 'gateway-clients.json').write_text(json.dumps(reports, indent=2) + '\n')
print(json.dumps(reports, indent=2))
