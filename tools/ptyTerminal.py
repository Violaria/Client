"""PTY harness shared by terminal acceptance and deployment verification."""

import fcntl, os, pty, re, select, struct, subprocess, termios, time


class Screen:
    def __init__(self, command, env, cwd=None):
        self.master, self.slave = pty.openpty()
        self.original = termios.tcgetattr(self.slave)
        self.output = bytearray()
        self.resize(110, 35)
        self.process = subprocess.Popen(
            command, env=env, cwd=cwd, stdin=self.slave, stdout=self.slave, stderr=self.slave
        )

    def resize(self, w, h):
        self.size = (w, h)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack('HHHH', h, w, 0, 0))

    def drain(self, seconds=0.15):
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            if select.select([self.master], [], [], 0.03)[0]:
                try:
                    self.output.extend(os.read(self.master, 65536))
                except OSError:
                    break

    def send(self, keys):
        os.write(self.master, keys if isinstance(keys, bytes) else keys.encode())
        self.drain()

    def paste(self, text, send=False, shown=None):
        """Paste text; with `shown`, wait until the terminal has drawn that part of it.

        The terminal withholds a send key that follows a paste too closely, so a
        caller that sends next waits for the paste to be drawn and then for that
        interval, instead of a fixed delay from the write.
        """
        start = len(self.output)
        self.send(b'\x1b[200~' + text.encode() + b'\x1b[201~' + (b'\x13' if send else b''))
        if shown:
            self.until(lambda: self.shows(shown, start))
            self.drain(0.5)

    def shows(self, text, start=0):
        """Whether the terminal has drawn text since output offset `start`. The view moves
        the cursor across blank cells, so words reach the PTY without the spaces between them."""
        drawn = re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', self.output[start:].decode(errors='replace'))
        return text.replace(' ', '') in drawn.replace(' ', '')

    def screen(self):
        """The text the terminal shows now, row by row. The view redraws only the cells
        that changed, so text it shows need not reach the PTY as one run of characters."""
        width, height = self.size
        grid = [[' '] * width for _ in range(height)]
        row = column = 0
        text = self.output.decode(errors='replace')
        for match in re.finditer(r'\x1b\[([0-9;?]*)([@-~])|\x1b[()=>O]?.?|([^\x1b])', text, re.DOTALL):
            if match.group(3) is not None:
                if match.group(3) not in '\r\n' and 0 <= row < height and 0 <= column < width:
                    grid[row][column] = match.group(3)
                column += 1
            elif match.group(2) == 'H':
                place = [int(part) if part else 1 for part in match.group(1).split(';')]
                row, column = place[0] - 1, (place[1] if len(place) > 1 else 1) - 1
            elif match.group(2) == 'J' and match.group(1) == '2':
                grid = [[' '] * width for _ in range(height)]
        return '\n'.join(''.join(cells).rstrip() for cells in grid)

    def until(self, predicate, timeout=8):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.drain(0.06)
            if predicate():
                return
            if self.process.poll() is not None:
                raise AssertionError('TUI stopped: ' + self.output.decode(errors='replace')[-3000:])
        raise AssertionError('Timed out: ' + self.output.decode(errors='replace')[-3000:])

    def finish(self, signum=None):
        if signum:
            self.process.send_signal(signum)
        else:
            self.send(b'\x11')
        self.until(lambda: self.process.poll() is not None, 8)
        self.drain()
        assert self.process.returncode == 0, self.output.decode(errors='replace')[-2000:]
        assert termios.tcgetattr(self.slave) == self.original, 'Terminal attributes not restored'
        assert b'\x1b[?1049l' in self.output and b'\x1b[?2004l' in self.output

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()
        os.close(self.master)
        os.close(self.slave)
