#!/usr/bin/env python3
"""The ranges of the NTTR, for `crates/app/data/positions/nevada.ron`: limits and frequencies, from the public manual of the range.

    pdftotext -layout afman13-212v1_nttr_add_a.pdf manual.txt
    python3 tools/make_ranges.py manual.txt > ranges.ron

AFMAN 13-212 volume 1, ACC supplement, NTTR addendum A, 24 July 2020, "no releasability restrictions": attachments 5 and 14. Works of the
government of the United States are in the public domain. The coordinates are written in two columns: down the left one, then the right one.
"""

import re
import sys

PLACE = re.compile(r"N(\d\d) (\d\d\.\d\d) W(\d\d\d)[ .](\d\d\.\d\d)")
# Table A14.1: those that fly on a range work on its frequency
FREQUENCIES = {
    "R-61": "341.925", "R-62": "234.250", "R-63": "361.600", "R-64": "288.800", "R-65": "225.450", "R-71": "335.450", "R-74": "228.000", "R-75": "363.900",
    "R-76": "354.300", "R-77": "293.500", "EC EAST": "293.500", "EC WEST": "293.500", "TPECR": "293.500", "ALAMO": "238.800", "CALIENTE": "289.300",
    "COYOTE": "234.325", "ELGIN": "281.025",
}
# Attachment 3, notes: who has them when nobody asked for them
OWNERS = {"R-64D": "CR", "R-64E": "CR", "R-64F": "CR", "R-64G": "CR", "SALLY CORRIDOR": "KE", "R-4808A": "DM", "R-4808S": "DM"}
# parts of others, or not to be scheduled
LEFT_OUT = {"TPECR (FAC A)", "TPECR (FAC B)", "R-4807A (SUBSET)", "R-63C EXTENSION AREA", "ALAMO CORRIDOR", "CTA", "GOMER TRIANGLE", "STA", "SHELF", "DORITO",
            "R-63B HIGH", "NTTR/UTTR TRANSITION CORRIDOR", "X-RAY EXTENSION", "AIR-TO-AIR GUNNERY AREA"}


def degrees(match):
    north, north_minutes, west, west_minutes = match.groups()
    return round(-(int(west) + float(west_minutes) / 60), 5), round(int(north) + float(north_minutes) / 60, 5)


def main(path):
    text = open(path, encoding="utf-8").read()
    text = text[text.rindex("BOUNDARY COORDINATES"):]
    tables = re.split(r"Table A5\.\d+\. ", text)[1:]
    for table in tables:
        name, _, rest = table.partition("\n")
        name = name.strip().rstrip(".").upper()
        if name in LEFT_OUT:
            continue
        left, right = [], []
        for line in rest.split("\n"):
            places = [degrees(match) for match in PLACE.finditer(line)]
            left += places[:1]
            right += places[1:]
        places = left + right
        # the first place is written again at the end
        if len(places) > 3 and places[-1] == places[0]:
            places.pop()
        if len(places) < 3:
            continue
        frequency = next((mhz for start, mhz in FREQUENCIES.items() if name.startswith(start)), "")
        owner = OWNERS.get(name, "BJ")
        limits = ", ".join(f"({longitude}, {latitude})" for longitude, latitude in places)
        print(f'        (name: "{name}", holder: "{owner}", frequency: "{frequency}", limits: [{limits}]),')


main(sys.argv[1])
