"""On-demand Android display for a co-located Armillarium. Shared video or one-shot capture."""

import argparse
import asyncio
import hashlib
import io
import json
import os
from pathlib import Path
import re
import secrets
import struct
from base64 import b64encode, b64decode
from urllib.parse import urlencode
import subprocess
import time

from PIL import Image, ImageChops


snapshot_interval = 0.1
video_interval = 0.05
max_parallel = 2
identify = 'getprop ro.kernel.qemu; settings get secure android_id; cat /proc/sys/kernel/random/boot_id'


async def adb(*args, limit=64 * 1024):
    process = await asyncio.create_subprocess_exec(
        'adb', *args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
    )
    data = bytearray()
    try:
        async with asyncio.timeout(2):
            while chunk := await process.stdout.read(65536):
                if len(data) + len(chunk) > limit:
                    raise ValueError('Overlong ADB reply')
                data.extend(chunk)
            if await process.wait():
                raise OSError('Android display unavailable')
            return bytes(data)
    finally:
        if process.returncode is None:
            try:
                process.kill()
            except ProcessLookupError:
                pass
            await process.communicate()


def lookup(profile, registration):
    entries = json.loads(profile.read_bytes())['Phones']
    (entry,) = [row for row in entries if row['Registration'] == registration]
    return entry


async def capture(profile, registration):
    entry = await asyncio.to_thread(lookup, profile, registration)
    target = entry['Configuration']['Target']
    rows = [line.split() for line in (await adb('devices', '-l')).decode().splitlines()]
    (row,) = [fields for fields in rows if fields[:2] == [target, 'device']]
    (transport,) = [field[13:] for field in row if re.fullmatch(r'transport_id:[0-9]+', field)]
    # No input or target from the viewer. Check the Android identity in the
    # same ADB transport as the pixels so a reconnect cannot retarget a read.
    raw = await adb('-t', transport, 'exec-out', 'settings get secure android_id; screencap -p', limit=24 * 1024 * 1024)
    identity, _, png = raw.partition(b'\n')
    if not re.fullmatch(b'[0-9a-fA-F]{16}', identity) or hashlib.sha256(identity).hexdigest() != entry['Identity']:
        return None
    jpeg = await asyncio.to_thread(encode, png)
    if entry == await asyncio.to_thread(lookup, profile, registration):
        return jpeg


def encode(png):
    with Image.open(io.BytesIO(png), formats=['PNG']) as image:
        if image.width * image.height > 16_777_216:
            return None
        image = image.convert('RGB')
        image.thumbnail((1200, 1200), Image.Resampling.BILINEAR)
        output = io.BytesIO()
        image.save(output, 'JPEG', quality=77)
        if output.tell() <= 512 * 1024:
            return output.getvalue()


async def verified(args):
    entry = await asyncio.to_thread(lookup, args.profile, args.registration)
    target = entry['Configuration']['Target']
    rows = [line.split() for line in (await adb('devices', '-l')).decode().splitlines()]
    (row,) = [fields for fields in rows if fields[:2] == [target, 'device']]
    (transport,) = [field[13:] for field in row if re.fullmatch(r'transport_id:[0-9]+', field)]
    # The fixed query of the device node. A local helper may answer it from an open shell.
    _, identity, _ = (await adb('-t', transport, 'shell', identify)).splitlines()
    if not re.fullmatch(b'[0-9a-fA-F]{16}', identity) or hashlib.sha256(identity).hexdigest() != entry['Identity']:
        raise ValueError()
    return entry, transport


class ViewerProof:
    """Check a fresh nonce on the original transport after each viewer frame."""

    def __init__(self, binding):
        self.binding = binding
        self.process = None
        self.lock = asyncio.Lock()
        self.closed = False
        self.oneshot = False

    def connected(self):
        return not self.oneshot and not self.closed and self.process is not None and self.process.returncode is None

    async def close(self):
        self.closed = True
        async with self.lock:
            if self.process:
                self.process.stdin.close()
                if self.process.returncode is None:
                    try:
                        self.process.kill()
                    except ProcessLookupError:
                        pass
                await self.process.wait()

    async def check(self, args):
        entry, transport = self.binding
        async with self.lock:
            if self.closed:
                return False
            if self.oneshot:
                return self.binding == await verified(args)
            first = self.process is None
            if first:
                self.process = await asyncio.create_subprocess_exec(
                    'adb',
                    '-t',
                    transport,
                    'shell',
                    '-T',
                    'while read n; do echo "$n $(settings get secure android_id)"; done',
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                    limit=128,
                )
            nonce = secrets.token_hex(16).encode()
            try:
                async with asyncio.timeout(1):
                    self.process.stdin.write(nonce + b'\n')
                    await self.process.stdin.drain()
                    reply = await self.process.stdout.readline()
            except (BrokenPipeError, ConnectionResetError):
                reply = b''
            if not reply and first:
                # Some ADB wrappers have no stdin. Only a full independent
                # check can authorize such a read. Never reuse a lost channel.
                self.oneshot = True
                return self.binding == await verified(args)
            if not re.fullmatch(nonce + rb' [0-9a-fA-F]{16}\n', reply):
                return False
            identity = reply.split()[1]
            return (
                self.connected()
                and hashlib.sha256(identity).hexdigest() == entry['Identity']
                and entry == await asyncio.to_thread(lookup, args.profile, args.registration)
            )


class Stability:
    """Count only fresh samples of the permitted viewport. Bound gradual drift too."""

    minimum = 0.300
    limit = 3.0

    def __init__(self):
        self.previous = self.anchor = None
        self.since = None

    def update(self, now, data):
        grid = b64decode(data['Sample'], validate=True)
        if len(grid) != 48 * 96:
            raise ValueError()
        size = data['Width'], data['Height']

        def quiet(old):
            if not old or size != old[0]:
                return False
            delta = [abs(a - b) for a, b in zip(grid, old[1])]
            return sum(delta) <= len(grid) * 2 and sum(d > 18 for d in delta) * 100 <= len(grid)

        if not quiet(self.previous) or not quiet(self.anchor):
            self.since = now
            self.anchor = size, grid
        self.previous = size, grid
        return now - self.since >= self.minimum


class VideoGap(ValueError):
    """The decoder stopped without a fresh frame."""


class Video:
    """One decoder per phone. Readers skip frames and never back up the decoder."""

    def __init__(self, args):
        self.args = args
        self.worker = self.latest = self.binding = self.proof = None
        self.changed = asyncio.Event()
        self.until = 0
        self.viewer = asyncio.Lock()
        self.lock = asyncio.Lock()

    async def next(self, binding):
        async with self.lock:
            if self.worker and not self.worker.done() and self.binding != binding:
                raise ValueError()
            self.until = time.monotonic() + 5
            if not self.worker or self.worker.done():
                self.binding = binding
                self.proof = ViewerProof(binding)
                self.worker = asyncio.create_task(self.run(binding))
        start = time.monotonic()
        async with asyncio.timeout(3):
            while self.binding == binding and not self.worker.done():
                if self.latest and self.latest[0] >= start:
                    return self.latest[1]
                await self.changed.wait()
        raise VideoGap()

    def signal(self):
        self.changed.set()
        self.changed = asyncio.Event()

    async def decode(self, pipe):
        data = bytearray()
        while chunk := await pipe.read(65536):
            data.extend(chunk)
            if len(data) > 1024 * 1024:
                raise ValueError()
            while (end := data.find(b'\xff\xd9')) >= 0:
                frame = bytes(data[: end + 2])
                del data[: end + 2]
                if frame.startswith(b'\xff\xd8') and len(frame) <= 512 * 1024:
                    self.latest = time.monotonic(), frame
                    self.signal()

    async def monitor(self, binding):
        while True:
            await asyncio.sleep(1)
            if await verified(self.args) != binding:
                return

    async def pump(self, ws, pipe):
        while time.monotonic() < self.until:
            message = await asyncio.to_thread(ws.recv)
            if not message:
                return
            if isinstance(message, bytes) and message.startswith(b'\0\0\0\1'):
                pipe.write(message)
                await asyncio.wait_for(pipe.drain(), 1)

    async def run(self, binding):
        import websocket

        target = binding[0]['Configuration']['Target']
        url = 'ws://127.0.0.1:%d/?' % self.args.video_port + urlencode(
            dict(action='proxy-adb', remote='tcp:8886', udid=target)
        )
        ws = process = None
        tasks = []
        try:
            ws = await asyncio.to_thread(
                websocket.create_connection, url, timeout=2, http_no_proxy=['127.0.0.1'], redirect_limit=0
            )
            await asyncio.to_thread(ws.recv)
            # scrcpy video parameters only. Input travels through the attested bridge.
            await asyncio.to_thread(
                ws.send_binary,
                struct.pack('>Biibhhhhhhbbiii', 101, 3500000, 30, 1, 720, 1600, 0, 0, 0, 0, 0, -1, 0, 0, 0),
            )
            process = await asyncio.create_subprocess_exec(
                'ffmpeg',
                '-nostdin',
                '-loglevel',
                'error',
                '-threads',
                '1',
                '-flags',
                'low_delay',
                '-probesize',
                '32',
                '-analyzeduration',
                '0',
                '-f',
                'h264',
                '-i',
                'pipe:0',
                '-an',
                '-fps_mode',
                'passthrough',
                '-threads',
                '1',
                '-q:v',
                '6',
                '-vcodec',
                'mjpeg',
                '-flush_packets',
                '1',
                '-f',
                'image2pipe',
                'pipe:1',
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
            )
            if await verified(self.args) != binding:
                return
            tasks = [
                asyncio.create_task(self.decode(process.stdout)),
                asyncio.create_task(self.pump(ws, process.stdin)),
                asyncio.create_task(self.monitor(binding)),
            ]
            await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        except (OSError, ValueError, KeyError, TypeError, websocket.WebSocketException):
            pass
        finally:
            proof, self.proof = self.proof, None
            self.latest = self.binding = None
            self.signal()
            for task in tasks:
                task.cancel()
            if ws:
                ws.shutdown()
            if process:
                process.stdin.close()
                if process.returncode is None:
                    try:
                        process.kill()
                    except ProcessLookupError:
                        pass
            await asyncio.gather(*tasks, return_exceptions=True)
            if process:
                await process.communicate()
            await proof.close()

    async def frame(self):
        proof = self.proof
        if proof and proof.connected():
            binding = proof.binding
            if binding[0] != await asyncio.to_thread(lookup, self.args.profile, self.args.registration):
                return None
        else:
            binding = await verified(self.args)
        # A static display may stop emitting H.264. Leave time for a
        # verified one-shot read inside the Host's three-second budget.
        try:
            async with asyncio.timeout(0.85):
                # Distinct pending reads must see distinct decoder ticks.
                async with self.viewer:
                    result = await self.next(binding)
        except (TimeoutError, VideoGap):
            if binding != await verified(self.args):
                return None
            result = await capture(self.args.profile, self.args.registration)
            if binding == await verified(self.args):
                return result
            return None
        proof = self.proof
        if not proof or proof.binding != binding:
            return None
        try:
            if await proof.check(self.args) and proof is self.proof:
                return result
        except (OSError, ValueError, TimeoutError):
            pass
        if proof is self.proof:
            self.worker.cancel()

    async def settled(self, binding, area):
        initial = time.monotonic()
        window = Stability()
        result = None
        stable = False
        try:
            async with asyncio.timeout(window.limit):
                while True:
                    frame = await self.next(binding)
                    observed = time.monotonic()
                    current = json.loads(await asyncio.to_thread(crop, frame, area))
                    stable = window.update(observed, current)
                    result = current
                    if stable:
                        break
        except TimeoutError:
            if result is None or self.binding != binding:
                raise
        result.update(Stable=stable, SettledMs=min(3000, round((time.monotonic() - initial) * 1000)))
        return json.dumps(result).encode()

    async def subscribe(self, reader, writer):
        binding = await verified(self.args)
        request = json.loads(await asyncio.wait_for(reader.readline(), 1))
        if request == {'Mode': 'Stream'}:
            while not reader.at_eof():
                frame = await self.next(binding)
                writer.write(struct.pack('>I', len(frame)) + frame)
                await asyncio.wait_for(writer.drain(), 1)
        elif request['Mode'] == 'Calibration' and request['Transport'] == binding[1]:
            async with asyncio.timeout(3):
                while not reader.at_eof():
                    frame = await self.next(binding)
                    point = await asyncio.to_thread(marker, frame, request['Challenge'], request['Count'])
                    if point is None:
                        continue
                    if binding == await verified(self.args):
                        writer.write(json.dumps(point).encode())
                        await writer.drain()
                    return
        elif request['Mode'] == 'Frame' and request['Transport'] == binding[1]:
            data = await self.settled(binding, request['Area'])
            if binding == await verified(self.args):
                writer.write(data)
                await asyncio.wait_for(writer.drain(), 1)


def marker(frame, challenge, count):
    """Decode only the transient blank surface, never export its pixels."""
    if type(challenge) is not int or not 0 < challenge < 2**32 or type(count) is not int or not 0 <= count <= 5:
        raise ValueError()
    with Image.open(io.BytesIO(frame), formats=['JPEG']) as image:
        w, h = image.size
        if w * h > 4000000 or min(w, h) < 164 or image.mode != 'RGB':
            raise ValueError()
        code = challenge << 3 | count

        def row(y):
            for i in range(35):
                r, g, b = image.getpixel(((2 * i + 7) * w // 82, y))
                if b < 155 or (min(r, g) < 165 if code >> i & 1 else r > 90 or g > 135):
                    return False
            return True

        if not row(h // 3) and not row(2 * h // 3):
            return None
        red, green, blue = image.split()
        mask = ImageChops.subtract(red, ImageChops.lighter(green, blue)).point(lambda n: 255 if n >= 125 else 0)
        box = mask.getbbox()
        data = dict(Width=w, Height=h)
        if not count:
            return data if not box else None
        if not box:
            return None
        x, y, r, b = box
        diameter = min(w, h) / 19
        if not all(0.7 * diameter <= d <= 1.3 * diameter for d in [r - x, b - y]):
            return None
        if mask.crop(box).histogram()[255] < diameter**2 * 0.45:
            return None
        return dict(data, X2=x + r, Y2=y + b)


def crop(frame, area):
    with Image.open(io.BytesIO(frame), formats=['JPEG']) as image:
        if image.width * image.height > 4000000:
            raise ValueError()
        x, y, r, b = [area[k] for k in ('Left', 'Top', 'Right', 'Bottom')]
        if not (0 <= x < r <= 1000 and 0 <= y < b <= 1000):
            raise ValueError()
        region = image.crop(
            (image.width * x // 1000, image.height * y // 1000, image.width * r // 1000, image.height * b // 1000)
        )
        # Keep the comparison grid local. Redact before encoding any model image.
        sample = region.convert('L').resize((48, 96), Image.Resampling.BOX)
        excluded = area.get('Excluded', [])
        if not isinstance(excluded, list) or len(excluded) > 48:
            raise ValueError()
        for left, top, right, bottom in excluded:
            if not (0 <= left < right <= 1000 and 0 <= top < bottom <= 1000):
                raise ValueError()
            x0, y0 = image.width * x // 1000, image.height * y // 1000
            rect = (
                image.width * left // 1000 - x0,
                image.height * top // 1000 - y0,
                (image.width * right + 999) // 1000 - x0,
                (image.height * bottom + 999) // 1000 - y0,
            )
            region.paste(0, rect)
        output = io.BytesIO()
        region.save(output, 'JPEG', quality=85)
        if output.tell() > 512 * 1024:
            raise ValueError()
        return json.dumps(
            dict(
                Frame=b64encode(output.getvalue()).decode(),
                Sample=b64encode(sample.tobytes()).decode(),
                Width=image.width,
                Height=image.height,
            )
        ).encode()


def prepare(path):
    directory = path.parent.stat()
    if directory.st_uid != os.getuid() or directory.st_mode & 0o077:
        raise PermissionError('Use a private socket directory')
    if path.is_socket() and path.lstat().st_uid == os.getuid():
        path.unlink()


async def serve(args):
    path = args.socket
    prepare(path)
    video = Video(args) if args.video_port else None
    frame_interval = video_interval if video else snapshot_interval
    active = []
    clients = 0
    next_capture = 0

    async def shared_frame(start):
        await asyncio.sleep(max(0, start - time.monotonic()))
        return await video.frame() if video else await capture(args.profile, args.registration)

    def request():
        nonlocal next_capture
        now = time.monotonic()
        # Coalesce simultaneous viewers. A second request may start while
        # the previous PNG is in transit. Never prefetch without a reader.
        if active and (len(active) >= max_parallel or (not video and now < next_capture - frame_interval / 2)):
            return active[-1]
        start = max(now, next_capture)
        next_capture = start + frame_interval
        task = asyncio.create_task(shared_frame(start))
        active.append(task)
        task.add_done_callback(active.remove)
        return task

    async def send(reader, writer, live=False):
        nonlocal clients
        clients += 1
        try:
            if clients > 16:
                return
            if live:
                return await video.subscribe(reader, writer)
            frame = await request()
            if frame:
                writer.write(frame)
                await asyncio.wait_for(writer.drain(), 1)
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError, Image.DecompressionBombError):
            pass  # Missing, disconnected or mismatched devices produce no frame.
        finally:
            clients -= 1
            writer.close()

    async with await asyncio.start_unix_server(send, path=path, limit=1024) as server:
        if video:
            prepare(args.feed)
            async with await asyncio.start_unix_server(lambda r, w: send(r, w, True), path=args.feed, limit=1024):
                await server.serve_forever()
        else:
            await server.serve_forever()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--socket', type=Path, required=True)
    parser.add_argument('--profile', type=Path, required=True)
    parser.add_argument('--registration', required=True)
    os.umask(0o177)
    parser.add_argument('--video-port', type=int)
    parser.add_argument('--feed', type=Path)
    args = parser.parse_args()
    if bool(args.video_port) != bool(args.feed) or args.socket == args.feed:
        parser.error('Video needs a separate private feed socket')
    asyncio.run(serve(args))
