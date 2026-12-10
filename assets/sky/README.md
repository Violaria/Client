# Sky data

`stars.csv` and `milkyWay.csv` are embedded in the client and drawn by its sky clock.

They are derived from the star catalogue (`stars.6.json`) and the Milky Way brightness contours (`mw.json`) of
[d3-celestial](https://github.com/ofrohn/d3-celestial) by Olaf Frohn, which `LICENSE` in this directory covers
(BSD 3-Clause). `tools/skyCatalogue.py` is the derivation: it takes a directory with the two source files and
writes the two tables.
