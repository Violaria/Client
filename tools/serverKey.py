"""The owner key an isolated Armillarium test server is reached with."""

import subprocess
from pathlib import Path


def issue(serverBinary: Path, config: Path, key: Path) -> None:
    """Creates the owner principal in the server's store and writes one of its keys to `key`, readable by its owner only.

    The server must not be running: the commands open its store directly.
    """

    def run(*arguments: str) -> str:
        return subprocess.run(
            [str(serverBinary), *arguments, '--config', str(config)], check=True, capture_output=True, text=True
        ).stdout

    run('principal', 'create', '--id', 'owner', '--name', 'Owner')
    secret = run('key', 'create', '--principal', 'owner', '--name', 'test').strip().splitlines()[-1]
    key.write_text(secret)
    key.chmod(0o600)
