#!/usr/bin/env python3
"""Checks a sprite sheet of the stage and shows it as a terminal shows it.

    stagePreview.py SHEET.png [--frames N] [--stands] [--png OUT.png] [--indexed] [--play] [--day]

One pixel of a sheet is one quarter of a cell. The report lists the size in
cells, pixels whose colour is no tone, cells that hold more than two colours,
and the share of cells that change from a frame to the next. `--png` writes
the picture with cells of 8 by 16 screen pixels, each cell reduced to two
colours as the client reduces it. `--play` plays the frames in the terminal
with quarter blocks and the 256-colour palette; `--indexed` writes the picture
in the colours of that palette's entries instead of the tones' own. `--stands` is for a figure
that stands on the horizon: its lowest row of cells is in the row of the line,
where the client shows the line on a ground of the colour of the figure's
foot, so the cells of that row must be whole.
"""

import argparse
import json
import pathlib
import random
import sys
import time

from PIL import Image

STAGE = pathlib.Path(__file__).resolve().parent.parent / 'assets' / 'stage'
QUARTERS = ' ▘▝▀▖▌▞▛▗▚▐▜▄▙▟█'
NIGHT = ((10, 14, 62), (28, 40, 110), 17)
DAY = ((74, 112, 196), (120, 156, 220), 68)
STAR = ((214, 200, 150), 179)
LINE = ((232, 232, 238), 255)
MARGIN = 2
STEP = 0.4


def indexed(entry):
    """The colour of an entry of the 256-colour palette, from 16 on."""
    if entry >= 232:
        return (8 + 10 * (entry - 232),) * 3
    cube = entry - 16
    return tuple(0 if part == 0 else 55 + 40 * part for part in (cube // 36, cube // 6 % 6, cube % 6))


def tones(stage):
    """The tones by colour: character, palette entry and whether it is a light."""
    listed = json.loads((stage / 'tones.json').read_text(encoding='utf-8'))
    return {tuple(tone['colour']): tone for tone in listed}


def frames(path, count, known):
    """The frames as rows of colours, None for a transparent pixel, and the pixels that are no tone."""
    image = Image.open(path).convert('RGBA')
    if image.width % count or image.width // count % 2 or image.height % 2:
        sys.exit(f'{path}: {image.width} by {image.height} pixels is not {count} frames of whole cells')
    wide = image.width // count
    strangers = []
    sheets = []
    for number in range(count):
        rows = []
        for y in range(image.height):
            row = []
            for x in range(wide):
                red, green, blue, alpha = image.getpixel((number * wide + x, y))
                colour = None if alpha == 0 else (red, green, blue)
                if colour is not None and (alpha != 255 or colour not in known):
                    strangers.append((number * wide + x, y, (red, green, blue, alpha)))
                row.append(colour)
            rows.append(row)
        sheets.append(rows)
    return sheets, strangers


def cells(frame):
    """The four pixels of each cell, by row and column of cells."""
    return [
        [(frame[r][c], frame[r][c + 1], frame[r + 1][c], frame[r + 1][c + 1]) for c in range(0, len(frame[0]), 2)]
        for r in range(0, len(frame), 2)
    ]


def reduced(cell, known):
    """A cell with two colours at most: the two that hold most of it, a light counted five times."""
    weight = {}
    for colour in cell:
        heavy = colour is not None and known.get(colour, {}).get('light')
        weight[colour] = weight.get(colour, 0) + (5 if heavy else 1)
    kept = sorted(weight, key=lambda colour: -weight[colour])[:2]

    def near(colour):
        if colour in kept:
            return colour
        solid = [other for other in kept if other is not None] or kept
        if colour is None:
            return kept[0]
        return min(solid, key=lambda other: sum((a - b) ** 2 for a, b in zip(other, colour)))

    return tuple(near(colour) for colour in cell)


def report(path, sheets, strangers, known, stands):
    first = cells(sheets[0])
    if stands and any(len(set(cell)) > 1 for frame in sheets for cell in cells(frame)[-1]):
        print('  the lowest row of cells, the row of the horizon line, has cells that are not whole')
    print(f'{path.name}: {len(sheets)} frames of {len(first[0])} by {len(first)} cells')
    for x, y, colour in strangers[:8]:
        print(f'  no tone: pixel {x},{y} has the colour {colour}')
    if len(strangers) > 8:
        print(f'  and {len(strangers) - 8} more pixels that are no tone')
    used = {colour for frame in sheets for row in frame for colour in row if colour is not None}
    lights = sum(1 for colour in used if known.get(colour, {}).get('light'))
    print(f'  tones used: {len(used)}, of them lights: {lights}')
    for number, frame in enumerate(sheets):
        crowded = [
            (column, row)
            for row, line in enumerate(cells(frame))
            for column, cell in enumerate(line)
            if len(set(cell)) > 2
        ]
        if crowded:
            print(f'  frame {number}: {len(crowded)} cells hold more than two colours, the first at {crowded[:4]}')
    if len(sheets) > 1:
        most = 0.0
        for number, frame in enumerate(sheets):
            here, there = cells(frame), cells(sheets[(number + 1) % len(sheets)])
            body = sum(1 for line in here for cell in line if any(colour is not None for colour in cell))
            changed = sum(1 for a, b in zip(here, there) for one, other in zip(a, b) if one != other)
            most = max(most, changed / max(1, body))
        print(f'  cells that change from a frame to the next: at most {most:.0%} of the figure')


def placed(grid, row, column, size, stands, known):
    """The cell of the picture at this place: of the figure, of the sky around it, or of the row of the line."""
    rows, columns = size
    figure = MARGIN <= column < columns - MARGIN and MARGIN <= row < MARGIN + len(grid)
    cell = reduced(grid[row - MARGIN][column - MARGIN], known) if figure else (None,) * 4
    if stands and row == rows - 1:
        cell = (next((colour for colour in cell if colour is not None), None),) * 4
    return cell


def sky(row, rows, day):
    top, low, _ = DAY if day else NIGHT
    share = row / max(1, rows - 1)
    return tuple(round(a + (b - a) * share) for a, b in zip(top, low))


def picture(sheets, known, day, out, stands, palette):
    """The frames one under another, as the terminal shows them, with a horizon line under each."""
    shown = sheets[:: max(1, len(sheets) // 4)][:4]
    columns = len(sheets[0][0]) // 2 + MARGIN * 2
    rows = len(sheets[0]) // 2 + MARGIN + (0 if stands else 1)
    image = Image.new('RGB', (columns * 8, (rows * 16 + 8) * len(shown) - 8), (0, 0, 0))
    random.seed(7)
    stars = {(random.randrange(columns * 2), random.randrange((rows - 1) * 2)) for _ in range(columns * rows // 12)}
    for number, frame in enumerate(shown):
        base = number * (rows * 16 + 8)
        grid = cells(frame)
        for row in range(rows):
            back = indexed((DAY if day else NIGHT)[2]) if palette else sky(row, rows, day)
            for column in range(columns):
                cell = placed(grid, row, column, (rows, columns), stands, known)
                for part, colour in enumerate(cell):
                    x, y = column * 8 + part % 2 * 4, base + row * 16 + part // 2 * 8
                    paint = back if colour is None else indexed(known[colour]['entry']) if palette else colour
                    image.paste(paint, (x, y, x + 4, y + 8))
                    spot = (column * 2 + part % 2, row * 2 + part // 2)
                    if colour is None and not day and spot in stars:
                        image.paste(STAR[0], (x + 1, y + 3, x + 3, y + 5))
            if row == rows - 1:
                image.paste(LINE[0], (0, base + row * 16 + 14, columns * 8, base + row * 16 + 16))
    image.resize((image.width * 2, image.height * 2), Image.NEAREST).save(out)
    print(f'  picture: {out}')


def play(sheets, known, day, stands):
    """Plays the frames on the alternate screen until Ctrl-C."""
    import termios

    grid = [cells(frame) for frame in sheets]
    columns, rows = len(grid[0][0]) + MARGIN * 2, len(grid[0]) + MARGIN + (0 if stands else 1)
    ground = (DAY if day else NIGHT)[2]
    keyboard = sys.stdin.fileno() if sys.stdin.isatty() else None
    saved = termios.tcgetattr(keyboard) if keyboard is not None else None
    if saved is not None:
        quiet = termios.tcgetattr(keyboard)
        quiet[3] &= ~termios.ECHO
        termios.tcsetattr(keyboard, termios.TCSADRAIN, quiet)
    sys.stdout.write('\x1b[?1049h\x1b[?25l\x1b[2J')
    try:
        number = 0
        while True:
            lines = []
            for row in range(rows):
                line = ''
                for column in range(columns):
                    cell = placed(grid[number], row, column, (rows, columns), stands, known)
                    order = sorted(set(cell), key=lambda colour: -cell.count(colour))
                    back, fore = order[0], order[-1]
                    mask = sum(1 << part for part, colour in enumerate(cell) if colour == fore and fore != back)
                    entry = [ground if colour is None else known[colour]['entry'] for colour in (fore, back)]
                    glyph = QUARTERS[mask]
                    if row == rows - 1:
                        glyph, entry[0] = '▁', LINE[1]
                    line += f'\x1b[38;5;{entry[0]};48;5;{entry[1]}m{glyph}'
                lines.append(line + '\x1b[0m')
            sys.stdout.write('\x1b[2;1H' + '\n'.join(lines))
            sys.stdout.flush()
            time.sleep(STEP)
            number = (number + 1) % len(grid)
    except KeyboardInterrupt:
        pass
    finally:
        sys.stdout.write('\x1b[0m\x1b[?25h\x1b[?1049l')
        sys.stdout.flush()
        if saved is not None:
            termios.tcsetattr(keyboard, termios.TCSADRAIN, saved)
            termios.tcflush(keyboard, termios.TCIFLUSH)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('sheet', type=pathlib.Path)
    parser.add_argument('--frames', type=int, default=1)
    parser.add_argument('--png', type=pathlib.Path)
    parser.add_argument('--play', action='store_true')
    parser.add_argument('--day', action='store_true')
    parser.add_argument('--stands', action='store_true')
    parser.add_argument('--indexed', action='store_true')
    parser.add_argument('--stage', type=pathlib.Path, default=STAGE)
    arguments = parser.parse_args()
    known = tones(arguments.stage)
    sheets, strangers = frames(arguments.sheet, arguments.frames, known)
    report(arguments.sheet, sheets, strangers, known, arguments.stands)
    if arguments.png:
        picture(sheets, known, arguments.day, arguments.png, arguments.stands, arguments.indexed)
    if arguments.play:
        play(sheets, known, arguments.day, arguments.stands)
    if strangers:
        sys.exit(1)


if __name__ == '__main__':
    main()
