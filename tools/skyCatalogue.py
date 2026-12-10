"""Derives the embedded sky data of the client from d3-celestial (https://github.com/ofrohn/d3-celestial, BSD 3-Clause).

Usage: python3 tools/skyCatalogue.py <directory with stars.6.json and mw.json> <output directory>

`stars.csv` holds right ascension, declination (degrees, J2000) and magnitude of the stars of magnitude 5.5 and
brighter, brightest first. `milkyWay.csv` holds points of the Milky Way with a weight in 0..1, lowest weight first:
the points lie along the galactic equator, wider and denser toward the galactic centre, and are thinned where the
measured brightness contours are faint. A picture keeps the points under a threshold that suits its scale.
"""

import json
import math
import random
import sys
from pathlib import Path

import numpy
from PIL import Image, ImageChops, ImageDraw

FAINTEST = 5.5
MAP_WIDTH, MAP_HEIGHT = 1440, 720
# Points per square degree on the galactic equator toward the centre.
PEAK = 1.3
WIDEST, NARROWEST = 8.5, 4.5
# Galactic x, y, z to equatorial x, y, z (J2000).
GALACTIC = (
    (-0.0548755604, 0.4941094279, -0.8676661490),
    (-0.8734370902, -0.4448296300, -0.1980763734),
    (-0.4838350155, 0.7469822445, 0.4559837762),
)


def stars(source: Path) -> list[tuple[float, float, float]]:
    rows = []
    for feature in json.loads(source.read_text())['features']:
        magnitude = feature['properties']['mag']
        if magnitude <= FAINTEST:
            longitude, latitude = feature['geometry']['coordinates']
            rows.append((longitude % 360, latitude, magnitude))
    return sorted(rows, key=lambda row: row[2])


def brightness(source: Path) -> numpy.ndarray:
    """How many of the five brightness contours cover each cell of an equirectangular map."""
    level = numpy.zeros((MAP_HEIGHT, MAP_WIDTH), dtype=int)
    for feature in json.loads(source.read_text())['features']:
        mask = Image.new('1', (MAP_WIDTH, MAP_HEIGHT), 0)
        for polygon in feature['geometry']['coordinates']:
            for ring in polygon:
                # Each ring is an outline of its own; one inside another is a gap in it (even-odd filling).
                # An outline is unwrapped so that it does not jump across the edge of the map, then drawn three times.
                points, last = [], None
                for longitude, latitude in ring:
                    longitude = (longitude + 180) % 360 - 180
                    if last is not None:
                        while longitude - last > 180:
                            longitude -= 360
                        while longitude - last < -180:
                            longitude += 360
                    last = longitude
                    points.append((longitude, latitude))
                if len(points) < 3:
                    continue
                for shift in (-360, 0, 360):
                    drawn = [
                        ((longitude + shift + 180) / 360 * MAP_WIDTH, (90 - latitude) / 180 * MAP_HEIGHT)
                        for longitude, latitude in points
                    ]
                    patch = Image.new('1', (MAP_WIDTH, MAP_HEIGHT), 0)
                    ImageDraw.Draw(patch).polygon(drawn, fill=1)
                    mask = ImageChops.logical_xor(mask, patch)
        level += numpy.array(mask, dtype=int)
    return level


def milkyWay(source: Path) -> list[tuple[float, float, float]]:
    level = brightness(source)
    generator = random.Random(11)
    rows = []
    for _ in range(int(PEAK * 360 * WIDEST * math.sqrt(2 * math.pi))):
        longitude = generator.uniform(0, 360)
        # 1 toward the galactic centre, 0 away from it.
        toward = (1 + math.cos(math.radians(longitude))) / 2
        sigma = NARROWEST + (WIDEST - NARROWEST) * toward
        latitude = generator.gauss(0, sigma)
        galactic = (
            math.cos(math.radians(latitude)) * math.cos(math.radians(longitude)),
            math.cos(math.radians(latitude)) * math.sin(math.radians(longitude)),
            math.sin(math.radians(latitude)),
        )
        x, y, z = (sum(row[index] * value for index, value in enumerate(galactic)) for row in GALACTIC)
        rightAscension = math.degrees(math.atan2(y, x)) % 360
        declination = math.degrees(math.asin(max(-1.0, min(1.0, z))))
        column = min(MAP_WIDTH - 1, int(((rightAscension + 180) % 360) / 360 * MAP_WIDTH))
        row = min(MAP_HEIGHT - 1, int((90 - declination) / 180 * MAP_HEIGHT))
        chance = sigma / WIDEST * (0.7 + 0.3 * toward) * (0.4 + 0.6 * min(int(level[row, column]), 3) / 3)
        roll = generator.random()
        if roll < chance:
            rows.append((rightAscension, declination, roll / chance))
    return sorted(rows, key=lambda row: row[2])


def write(path: Path, header: str, rows: list[tuple[float, float, float]], digits: int) -> None:
    # A right ascension that rounds up to 360 is 0.
    lines = [header] + [f'{round(first, 2) % 360:.2f},{second:.2f},{third:.{digits}f}' for first, second, third in rows]
    path.write_text('\n'.join(lines) + '\n')


def main() -> None:
    source, target = Path(sys.argv[1]), Path(sys.argv[2])
    write(target / 'stars.csv', 'rightAscension,declination,magnitude', stars(source / 'stars.6.json'), 2)
    write(target / 'milkyWay.csv', 'rightAscension,declination,weight', milkyWay(source / 'mw.json'), 3)


if __name__ == '__main__':
    main()
