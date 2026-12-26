#!/usr/bin/env python3
"""Writes the airspace of the DCS theatres that the program holds: crates/app/data/airspace/<theatre>/*.geojson.

    pip install shapely
    python3 tools/make_airspace.py [theatre ...]

- Approaches: SimAware TRACON Project; control regions: VAT-Spy Data Project. Both CC BY-SA 4.0: see NOTICE.
- Class B, restricted areas and minimum vectoring altitudes, where the United States publish them: FAA, public domain.
"""

import json
import os
import re
import sys
import urllib.parse
import urllib.request
import xml.etree.ElementTree as xml

import shapely
from shapely.geometry import MultiLineString, box, mapping, shape

OUTPUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "app", "data", "airspace")
VATSPY = "https://raw.githubusercontent.com/vatsimnetwork/vatspy-data-project/master/"
APPROACHES = "https://github.com/vatsimnetwork/simaware-tracon-project/releases/download/v1.2.16/TRACONBoundaries.geojson"
FAA = "https://services6.arcgis.com/ssFJjBXIUyZDrSYZ/arcgis/rest/services/"
MINIMUM_ALTITUDES = {"nevada": "https://aeronav.faa.gov/MVA_Charts/aixm/L30_LAS_MVA.xml"}
# west, south, east, north: those of crates/app/src/theatres.rs
BOUNDS = {
    "caucasus": (34.0, 40.5, 47.0, 46.0), "persian_gulf": (50.0, 22.0, 61.0, 31.5), "nevada": (-119.5, 33.5, -111.0, 39.5), "syria": (30.0, 30.5, 43.0, 38.5),
    "normandy": (-4.5, 47.5, 4.5, 52.5), "marianas": (142.5, 11.5, 148.0, 21.0), "sinai": (27.5, 25.5, 37.0, 33.0), "kola": (10.0, 63.5, 43.0, 72.0),
    "afghanistan": (59.5, 28.5, 75.5, 39.5), "iraq": (38.0, 28.0, 50.0, 38.0), "south_atlantic": (-76.0, -57.0, -56.0, -48.0), "germany": (4.5, 48.5, 16.0, 55.5),
}
AMERICAN = ("nevada", "marianas")
# degrees that a line may move by: some 100 m
SIMPLER = 0.001


def fetched(url):
    # a generic name: some of these servers refuse that of Python
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"}), timeout=60) as answer:
        return answer.read()


def feature(geometry, name=None, color=None):
    rounded = json.loads(json.dumps(mapping(geometry)), parse_float=lambda text: round(float(text), 4))
    properties = {key: value for key, value in (("name", name), ("stroke", color)) if value}
    return {"type": "Feature", "properties": properties, "geometry": rounded}


def areas_of(geometry):
    """Only its surfaces: cutting leaves lines and points."""
    parts = getattr(geometry, "geoms", [geometry])
    return [part for part in parts if part.geom_type == "Polygon" and part.area > 1e-6]


def approaches(theatre, features):
    """Each with its name once, in its largest area. The shapes stay whole: one goes beyond the theatre by little."""
    here = {}
    for one in features:
        area = shapely.make_valid(shape(one["geometry"]))
        if area.representative_point().within(theatre):
            name = re.split(r"\s+(?:Tower|Approach|Appraoch|Radar|Arrival|Director|Information|Krug|Control)\b", one["properties"]["name"])[0].upper()
            here.setdefault(name, []).extend(areas_of(area))
    written = []
    for name, areas in here.items():
        areas = sorted({area.simplify(SIMPLER).normalize() for area in areas}, key=lambda area: (-area.area, area.wkt))
        written += [feature(area, None if index else name, "#4f8f86") for index, area in enumerate(areas)]
    return written


def regions(theatre, features, listed):
    """The regions that airports are in, not the sectors they are divided into. A line between two of them is drawn once."""
    firs, airports = (re.search(rf"\[{section}\](.*?)(?=\n\[|\Z)", listed, re.S)[1].splitlines() for section in ("FIRs", "Airports"))
    used = {line.split("|")[5] for line in airports if line.count("|") >= 5}
    names = {}
    for line in firs:
        code, name, _, boundary = (line.split("|") + [""] * 4)[:4]
        if code in used and "-" not in code:
            names.setdefault(boundary or code, f"{code} {name}".upper())
    edges, written = [], []
    for one in features:
        name = names.get(one["properties"]["id"])
        area = shapely.make_valid(shape(one["geometry"]))
        inside = areas_of(area.intersection(theatre)) if name else []
        if not inside:
            continue
        edges.append(area.simplify(SIMPLER).boundary.intersection(theatre))
        largest = max(inside, key=lambda part: part.area)
        if largest.area > 0.5:
            written.append(feature(largest.representative_point(), name, "#8d83ab"))
    lines = shapely.line_merge(shapely.unary_union(edges))
    lines = [line for line in getattr(lines, "geoms", [lines]) if line.geom_type == "LineString"]
    return [feature(MultiLineString(lines), None, "#7a7096"), *written]


def faa(layer, bounds, where, name_of, color):
    asked = {"where": where, "geometry": ",".join(map(str, bounds)), "geometryType": "esriGeometryEnvelope", "inSR": 4326, "outSR": 4326, "outFields": "*", "f": "geojson"}
    found = json.loads(fetched(f"{FAA}{layer}/FeatureServer/0/query?{urllib.parse.urlencode(asked)}"))["features"]
    return [feature(shape(one["geometry"]).simplify(SIMPLER / 4), name_of(one["properties"]), color) for one in found]


def level(value):
    return f"{int(value) // 100:02}" if int(value) > 0 else "SFC"


def minimum_altitudes(url):
    inside = lambda element, name: [found for found in element.iter() if found.tag.rsplit("}", 1)[-1] == name]
    written = []
    for airspace in inside(xml.fromstring(fetched(url)), "Airspace"):
        rings = [[float(value) for value in ring.text.split()] for ring in inside(airspace, "posList")]
        outside, *holes = [list(zip(ring[::2], ring[1::2])) for ring in rings]
        written.append(feature(shapely.Polygon(outside, holes).simplify(SIMPLER / 4), level(inside(airspace, "minimumLimit")[0].text), "#5f717a"))
    return written


def main():
    approach_areas = json.loads(fetched(APPROACHES))["features"]
    region_areas, listed = json.loads(fetched(VATSPY + "Boundaries.geojson"))["features"], fetched(VATSPY + "VATSpy.dat").decode()
    for name in sys.argv[1:] or BOUNDS:
        theatre = box(*BOUNDS[name])
        layers = {"approaches": approaches(theatre, approach_areas), "regions": regions(theatre, region_areas, listed)}
        if name in AMERICAN:
            reserved = "TYPE_CODE IN ('R','P','MOA','W')"
            layers["restricted"] = faa("Special_Use_Airspace", BOUNDS[name], reserved, lambda area: area["NAME"].removesuffix(" MOA"), "#9c6a5c")
            layers["class_b"] = faa("Class_Airspace", BOUNDS[name], "CLASS='B'", lambda area: f"{level(area['UPPER_VAL'])}/{level(area['LOWER_VAL'])}", "#4f7fb5")
        if name in MINIMUM_ALTITUDES:
            layers["minimum_altitudes"] = minimum_altitudes(MINIMUM_ALTITUDES[name])
        os.makedirs(os.path.join(OUTPUT, name), exist_ok=True)
        for layer, features in layers.items():
            if features:
                text = json.dumps({"type": "FeatureCollection", "features": features}, separators=(",", ":"), ensure_ascii=False)
                with open(os.path.join(OUTPUT, name, f"{layer}.geojson"), "w", encoding="utf-8", newline="\n") as file:
                    file.write(text + "\n")
                print(name, layer, len(features), "features,", len(text) // 1024, "KB")


main()
