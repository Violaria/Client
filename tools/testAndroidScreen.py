"""Private display invariants with synthetic frames. No phone required."""

import asyncio
import io
import json
import unittest
from base64 import b64decode
from unittest.mock import AsyncMock, patch

from PIL import Image
import androidScreen as screen


class Display(unittest.IsolatedAsyncioTestCase):
    def test_viewport(self):
        image = Image.new('RGB', (320, 640), 'white')
        image.paste('black', (0, 0, 320, 200))
        buf = io.BytesIO()
        image.save(buf, 'JPEG')
        box = dict(Left=0, Top=500, Right=1000, Bottom=750)
        result = json.loads(screen.crop(buf.getvalue(), box))
        frame = Image.open(io.BytesIO(b64decode(result['Frame'])))
        self.assertEqual(frame.size, (320, 160))
        self.assertEqual(b64decode(result['Sample']), bytes([255]) * (48 * 96))
        for invalid in (dict(Top=-1), dict(Right=1001), dict(Bottom=500)):
            with self.assertRaises(ValueError):
                screen.crop(buf.getvalue(), box | invalid)

    async def test_fanout_and_no_reuse_after_disconnect(self):
        video = screen.Video(None)
        ready = asyncio.Event()
        close = asyncio.Event()

        async def run(binding):
            await ready.wait()
            video.latest = screen.time.monotonic(), b'new'
            video.signal()
            await close.wait()
            video.latest = None
            video.binding = None
            video.signal()

        video.run = AsyncMock(side_effect=run)
        video.latest = 0, b'expired'
        readers = [asyncio.create_task(video.next('one')) for _ in range(2)]
        await asyncio.sleep(0)
        with self.assertRaises(ValueError):
            await video.next('two')
        ready.set()
        self.assertEqual(await asyncio.gather(*readers), [b'new', b'new'])
        video.run.assert_awaited_once()
        stale = asyncio.create_task(video.next('one'))
        await asyncio.sleep(0)
        close.set()
        with self.assertRaises(ValueError):
            await stale

    async def test_gap_only_falls_back_for_same_viewer(self):
        video = screen.Video(screen.argparse.Namespace(profile='p', registration='r'))
        for cause in (TimeoutError(), screen.VideoGap()):
            video.next = AsyncMock(side_effect=cause)
            with (
                patch.object(screen, 'verified', return_value='a'),
                patch.object(screen, 'capture', return_value=b'new') as read,
            ):
                self.assertEqual(await video.frame(), b'new')
                read.assert_awaited_once_with('p', 'r')
            with patch.object(screen, 'verified', side_effect=['a', 'b']), patch.object(screen, 'capture') as read:
                self.assertIsNone(await video.frame())
                read.assert_not_called()
            with (
                patch.object(screen, 'verified', side_effect=['a', 'a', 'b']),
                patch.object(screen, 'capture', return_value=b'stale'),
            ):
                self.assertIsNone(await video.frame())
        video.next = AsyncMock(side_effect=ValueError())
        with patch.object(screen, 'verified', return_value='a'), patch.object(screen, 'capture') as read:
            with self.assertRaises(ValueError):
                await video.frame()
            read.assert_not_called()

    async def test_rebind_discards_pixels(self):
        video = screen.Video(None)
        video.next = AsyncMock(return_value=b'pixels')
        with patch.object(screen, 'verified', side_effect=['old', 'new']):
            self.assertIsNone(await video.frame())


if __name__ == '__main__':
    unittest.main()
