#!/usr/bin/env python3
"""Writes the charts and the heights of the DCS theatres that the program holds: crates/app/data/theatres/*.ron and *.png.

    pip install numpy pillow ppigrf rasterio shapely
    python3 tools/make_theatres.py CACHE [theatre ...]

CACHE is a folder outside the repository: about 5 GB of public data are downloaded into it once.

- Heights, coast: Copernicus DEM GLO-90 and its mask of the water. The notices its licence asks for are in NOTICE.
- Airfields: OurAirports, public domain.
- Magnetic variation: IGRF, through `ppigrf`.

A chart counts nautical miles from its origin as `picture::placement::chart_position` does: a minute of latitude each, longitudes shrunk by the
cosine of the latitude of the origin. The heights are in the same flat metres.
"""

import concurrent.futures
import csv
import datetime
import math
import os
import re
import sys
import unicodedata
import urllib.request

import numpy
import ppigrf
import rasterio
import rasterio.features
import shapely
from PIL import Image
from rasterio.transform import Affine

DEM = "https://copernicus-dem-90m.s3.amazonaws.com"
AIRPORTS = "https://davidmegginson.github.io/ourairports-data"
OUTPUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "app", "data", "theatres")
METRES_PER_NM = 1852.0
METRES_PER_FOOT = 0.3048
# added to every height of the pictures, which hold no negative number
LIFT_M = 1000
# of the mask of the water: 6 seconds of arc, some 180 m
MASK_PER_DEGREE = 600
OCEAN = 1
# corners of one piece of the sea: the program cuts each into triangles, in a time that grows with their square
MOST_CORNERS = 250


class Theatre:
    """`bounds` and `airfields`: west, south, east, north. `coast_m`: how far the drawn coast may be from the true one. `island_km2`: the smallest that is
    kept. Civil airfields are taken from `least_runway_ft` on; those of DCS that this would leave out are in `also`."""

    def __init__(self, name, bounds, cell_m, coast_m, island_km2, year=2020, airfields=None, least_runway_ft=5900, also="", never="", names=None, is_complete=False):
        self.name = name
        self.west, self.south, self.east, self.north = bounds
        self.cell_m, self.coast_m, self.island_km2 = cell_m, coast_m, island_km2
        self.year = year
        self.airfield_bounds = airfields or bounds
        self.least_runway_ft = least_runway_ft
        self.also, self.never, self.names = also.split(), never.split(), names or {}
        # `names` holds every airfield that DCS has there: no other is taken
        self.is_complete = is_complete
        self.origin = (round((self.south + self.north) / 2, 2), round((self.west + self.east) / 2, 2))

    def flat(self, longitude, latitude):
        latitude_0, longitude_0 = self.origin
        return (longitude - longitude_0) * 60 * math.cos(math.radians(latitude_0)) * METRES_PER_NM, (latitude - latitude_0) * 60 * METRES_PER_NM


# The bounds are wider than what is known of each map of DCS: what is sure is that its airfields are inside. Not sure: how far south Sinai goes, how far
# east Afghanistan and Kola go, whether Iraq reaches Kuwait, how far north Marianas goes.
THEATRES = {
    "caucasus": Theatre("Caucasus", (34.0, 40.5, 47.0, 46.0), 500, 90, 0.5, is_complete=True, names={
        "URKA": "Anapa", "UGSB": "Batumi", "URMO": "Beslan", "URKG": "Gelendzhik", "UG0U": ("Gudauta", "UG23"), "URKK": "Krasnodar-Pashkovsky",
        "RU-0089": ("Krymsk", "URKW"), "UGKO": "Kutaisi", "RU-10062": ("Maykop", "URKH"), "URMM": "Mineralnye Vody", "URMN": "Nalchik", "URSS": "Sochi",
        "UG24": "Soganlug", "UGSS": "Sukhumi", "UGTB": "Tbilisi", "UG27": "Vaziani"}),
    "persian_gulf": Theatre("Persian Gulf", (50.0, 22.0, 61.0, 31.5), 650, 300, 1.0, also="OIKP OMAJ", names={
        "OMAM": "Al Dhafra", "OMAA": "Abu Dhabi", "OMAD": "Al Bateen", "OMDW": "Al Maktoum", "OMRK": "Ras Al Khaimah", "OIBS": "Sirri", "OIBK": "Kish", "OIBP": "Asaluyeh", "OIKK": "Kerman",
        "OISS": "Shiraz", "OIZC": "Chabahar", "OBBS": "Sheikh Isa", "OIKQ": "Qeshm", "OEDR": "Dhahran", "OOSH": "Sohar"}),
    "nevada": Theatre("Nevada", (-119.5, 33.5, -111.0, 39.5), 600, 300, 2.0, airfields=(-118.95, 34.6, -112.5, 38.95), least_runway_ft=5000, also="KHND", names={
        "KXTA": "Groom Lake", "KLSV": "Nellis", "KINS": "Creech", "KTNX": "Tonopah Test Range", "KLAS": "Las Vegas", "K61B": "Boulder City", "K67L": "Mesquite", "KIFP": "Laughlin", "KEDW": "Edwards",
        "KNID": "China Lake", "KMHV": "Mojave", "KPMD": "Palmdale", "KBIH": "Bishop", "KBYS": "Bicycle Lake", "KNXP": "Twentynine Palms", "KSGU": "St George", "KCDC": "Cedar City", "KHII": "Lake Havasu",
        "KTPH": "Tonopah", "KVGT": "North Las Vegas"}),
    "syria": Theatre("Syria", (30.0, 30.5, 43.0, 38.5), 650, 250, 1.0, names={
        "LTAG": "Incirlik", "LTAF": "Adana", "LTDA": "Hatay", "LTAJ": "Gaziantep", "LTFG": "Gazipasa", "LTCS": "Sanliurfa", "LTDB": "Cukurova", "LCRA": "Akrotiri", "LCLK": "Larnaca", "LCPH": "Paphos",
        "LCEN": "Ercan", "OLBA": "Beirut", "OLKA": "Rene Mouawad", "OLRA": "Rayak", "OSDI": "Damascus", "OSAP": "Aleppo", "OSLK": "Bassel Al-Assad", "OSPR": "Palmyra",
        "OSDZ": "Deir ez-Zor", "OSKL": "Qamishli", "SY-0035": ("Tabqa", "TBQ"), "LLBG": "Ben Gurion", "LLHA": "Haifa", "LLRD": "Ramat David", "LLNV": "Nevatim", "LLRM": "Ramon", "LLEK": "Tel Nof",
        "LLHB": "Hatzerim", "LLHS": "Hatzor", "LL59": ("Palmachim", "LLPL"), "LLIB": "Rosh Pina", "OJAI": "Queen Alia", "OJAM": "Marka", "OJHF": "Prince Hassan", "OJHR": "H4", "OJMF": "King Hussein",
        "OJMS": "Muwaffaq Salti", "JO-0001": ("King Abdullah II", "KAB"), "OS57": "Abu al-Duhur", "OS58": "Hama", "OS60": "Thalah", "OS61": "Al-Dumayr", "OS62": "Jirah", "OS63": "Marj Ruhayyil",
        "OS64": "An Nasiriyah", "OS65": "Shayrat", "OS66": "Kuweires", "OS67": "Mezzeh", "OS68": "Sayqal", "OS69": "Khalkhalah", "OS70": "Al Qusayr", "OS71": "Minakh", "OS72": "Tiyas",
        "Z19O": ("Wujah Al Hajar", "WAH"), "HEAR": "El Arish", "HEGR": "El Gora", "HE28": "Gebel El Basur", "HE32": "Al Mansurah", "HE35": "Abu Suwayr", "HEIS": "Al Ismailiyah", "LTAI": "Antalya",
        "LTAN": "Konya", "LTFC": "Isparta", "ORAA": "Al-Asad"}),
    "normandy": Theatre("Normandy and the Channel", (-4.5, 47.5, 4.5, 52.5), 600, 300, 1.0, year=1944, also="LFAC LFOC LFPN EGWU EGKB LFRF", names={
        "GB-1215": ("Manston", "EGMH"), "EGMD": "Lydd", "LFRK": "Carpiquet", "LFOE": "Evreux", "LFPG": "Charles de Gaulle", "LFPB": "Le Bourget", "LFPO": "Orly", "LFPC": "Creil", "LFOB": "Beauvais",
        "LFOJ": "Orleans-Bricy", "LFRC": "Cherbourg", "LFRG": "Deauville", "LFQQ": "Lille", "LFQT": "Merville", "LFOH": "Le Havre", "LFOP": "Rouen", "LFPM": "Melun", "LFPT": "Cormeilles",
        "LFPV": "Villacoublay", "EGLL": "Heathrow", "EGKK": "Gatwick", "EGSS": "Stansted", "EGGW": "Luton", "EGLF": "Farnborough", "EBAW": "Antwerp", "EBOS": "Ostend", "EBKT": "Kortrijk",
        "EBBR": "Brussels", "EBCI": "Charleroi", "EHRD": "Rotterdam", "EGDM": "Boscombe Down", "EGDX": "St Athan", "EGUW": "Wattisham"}),
    "marianas": Theatre("Marianas", (142.5, 11.5, 148.0, 21.0), 600, 100, 0.3, names={
        "PGUA": "Andersen", "PGUM": "Antonio B. Won Pat", "PGRO": "Rota", "PGSN": "Saipan", "PGWT": "Tinian"}),
    "sinai": Theatre("Sinai", (27.5, 25.5, 37.0, 33.0), 600, 250, 1.0, also="OJHF", names={
        "HECA": "Cairo", "HECW": "Cairo West", "HEAR": "El Arish", "HEGR": "El Gora", "HE28": "Gebel El Basur", "HE32": "Al Mansurah", "HE35": "Abu Suwayr", "HE39": "As Salihiyah", "HEIS": "Al Ismailiyah",
        "HE34": "Kibrit", "HE36": "Bir Hasanah", "HE37": "Bilbeis", "HE38": "Wadi Abu Rish", "HE42": "Quwaysina", "HE12": "Inshas", "HE30": "Kom Awshim", "HE25": "El Minya", "HE21": "Ras Shukeir",
        "HEGS": "Jiyanklis", "HEBA": "Borg El Arab", "HEBS": "Beni Suef", "HEAZ": "Almaza", "HECP": "Wadi al Jandali", "HESC": "St Catherine", "HETR": "El Tor", "HETB": "Taba", "HESH": "Sharm El Sheikh",
        "HEGN": "Hurghada", "LLBG": "Ben Gurion", "LLEK": "Tel Nof", "LLHB": "Hatzerim", "LLHS": "Hatzor", "LL59": ("Palmachim", "LLPL"), "LLNV": "Nevatim", "LLRM": "Ramon", "LLER": "Eilat Ramon",
        "LLOV": "Ovda", "LLRD": "Ramat David", "OJAQ": "Aqaba", "OJMS": "Muwaffaq Salti", "OJAI": "Queen Alia", "OJAM": "Marka", "OETB": "Tabuk", "HEMA": "Marsa Alam", "HESG": "Sohag"}),
    "kola": Theatre("Kola", (10.0, 63.5, 43.0, 72.0), 800, 600, 6.0, also="ESUP ESUD ESNG EFPU", names={
        "ENBO": "Bodo", "ENAN": "Andoya", "ENAT": "Alta", "ENDU": "Bardufoss", "ENEV": "Evenes", "ENKR": "Kirkenes", "ENNA": "Banak", "ENTC": "Tromso", "EFRO": "Rovaniemi", "EFKE": "Kemi-Tornio",
        "EFKT": "Kittila", "EFSO": "Sodankyla", "ESNQ": "Kiruna", "ESPA": "Kallax", "ESPE": "Vidsel", "ESNJ": "Jokkmokk", "ULMM": "Murmansk", "RU-10046": ("Kirovsk-Apatity", "ULMK"),
        "RU-10057": ("Severomorsk-1", "SV1"), "RU-10058": ("Severomorsk-3", "SV3"), "RU-1110": ("Monchegorsk", "MCG"), "RU-4464": ("Olenya", "OLN"), "RU-5276": ("Kilpyavr", "KLP"),
        "RU-0002": ("Afrikanda", "AFR"), "RU-0059": ("Alakurtti", "ALK"), "ULAH": "Vaskovo"}),
    "afghanistan": Theatre("Afghanistan", (59.5, 28.5, 75.5, 39.5), 800, 300, 2.0, names={
        "OAIX": "Bagram", "OAKB": "Kabul", "OAKN": "Kandahar", "OAHR": "Herat", "OASD": "Shindand", "OABT": "Bost", "OATN": "Tarinkot", "OAJL": "Jalalabad", "OAKS": "Khost", "OAMN": "Maymana",
        "OAMS": "Mazar-i-Sharif", "OAUZ": "Kunduz", "OAFZ": "Fayzabad", "OPRN": "Nur Khan", "OPPS": "Peshawar", "OPLA": "Lahore", "OPIS": "Islamabad", "OPQT": "Quetta", "VIAR": "Amritsar"}),
    "iraq": Theatre("Iraq", (38.0, 28.0, 50.0, 38.0), 700, 300, 2.0, also="OIAJ", names={
        "ORBI": "Baghdad", "ORBD": "Balad", "ORAT": "Al-Taquddum", "ORAA": "Al-Asad", "ORSH": "Al-Sahra", "ORQW": "Qayyarah West", "ORBM": "Mosul", "ORER": "Erbil", "ORKK": "Kirkuk", "ORSU": "Sulaimaniyah",
        "ORBR": "Bashur", "ORMM": "Basra", "ORNI": "Najaf", "ORTL": "Tallil", "ORUB": "Al-Kut", "ORTF": "Tal Afar", "ORTI": "Al-Taji", "OJHR": "H4", "OKAS": "Ali Al Salem", "OIAA": "Abadan",
        "OIAW": "Ahvaz", "OICC": "Kermanshah", "OEPA": "Qaisumah", "OIAI": "Masjed Soleyman", "OIGG": "Rasht"}),
    "south_atlantic": Theatre("South Atlantic", (-76.0, -57.0, -56.0, -48.0), 750, 800, 12.0, least_runway_ft=4600, names={
        "EGYP": "Mount Pleasant", "SFAL": "Port Stanley", "SAWG": "Rio Gallegos", "SAWE": "Rio Grande", "SAWH": "Ushuaia", "SAWC": "El Calafate", "SAWJ": "San Julian", "SAWU": "Puerto Santa Cruz",
        "SAWT": "Rio Turbio", "SAWR": "Gobernador Gregores", "SA33": ("Luis Piedrabuena", "CLP"), "AR-0316": ("Rio Chico", "RCH"), "SCCI": "Punta Arenas", "SCFM": "Porvenir", "SCGZ": "Puerto Williams",
        "SCNT": "Puerto Natales", "SCSB": "Franco Bianco", "SCSS": "San Sebastian", "SCDW": "Almirante Schroeders", "SCBS": "Posesion"}),
    "germany": Theatre("Germany Cold War", (4.5, 48.5, 16.0, 55.5), 650, 350, 2.0, least_runway_ft=6500, never="EDDB",
        also="EDAX EDBC EDCP EDCY EDON EDOV EDRB EDRZ EBBX EBSU EBWE LFJY EDQG ETHC ETHB LKPC", names={
        "DE-0440": ("Schonefeld", "EDDB"), "DE-0456": ("Tempelhof", "EDDI"), "DE-0876": ("Tegel", "EDDT"), "DE-0877": ("Parchim", "EDOP"), "DE-0882": ("Jever", "ETNJ"), "DE-0886": ("Gutersloh", "ETUO"),
        "DE-0903": ("Ahlhorn", "ETNA"), "NL-0144": ("Soesterberg", "EHSB"), "NL-0146": ("De Peel", "EHDP"), "EDDF": "Frankfurt", "EDDH": "Hamburg", "EDDP": "Leipzig", "EDDN": "Nuremberg", "EDDS": "Stuttgart",
        "EDFH": "Hahn", "EDLV": "Laarbruch", "ETNL": "Laage", "EDAC": "Altenburg", "ETAR": "Ramstein", "ETAD": "Spangdahlem", "ETSI": "Ingolstadt", "EDHI": "Finkenwerder", "ETMN": "Nordholz",
        "EDSB": "Sollingen", "EHAM": "Schiphol", "LKPR": "Prague"}),
}

# Airfields of DCS whose runway OurAirports does not have: name, code, latitude and longitude of the middle, first end, true heading, length in feet. Measured
# to some 20 m and half a degree on pictures of Sentinel-2 of 2022 and 2023, but Novorossiysk, long built over: from memory of DCS, to be checked. Ends are
# named after the magnetic heading.
IRAQI_DESERT = [
    ("H1", "H1", 33.8163, 41.4366, "12", 123.6, 9813), ("H2", "H2", 33.3600, 40.6052, "11", 112.1, 13019), ("H3", "H3", 32.9362, 39.7456, "11", 111.4, 9733),
    ("H3 Northwest", "H3NW", 33.0758, 39.5970, "12", 122.3, 10870), ("H3 Southwest", "H3SW", 32.7431, 39.6029, "12", 121.5, 7677), ("Ruwayshid", "RUW", 32.4055, 39.1289, "09", 95.7, 10062),
]
UNLISTED = {
    "caucasus": [
        ("Senaki", "UGKS", 42.2402, 42.0507, "09", 94.1, 7786), ("Kobuleti", "UG5X", 41.9290, 41.8629, "07", 75.4, 7874), ("Krasnodar-Center", "URKL", 45.0842, 38.9445, "09", 86.2, 8196),
        ("Mozdok", "XRMF", 43.7902, 44.5993, "08", 89.6, 11391), ("Novorossiysk", "URKN", 44.668, 37.778, "04", 43.6, 5840),
    ],
    "persian_gulf": [("Liwa", "OMLW", 23.6513, 53.8237, "13", 131.1, 12620)],
    "syria": [*IRAQI_DESERT, ("Gecitkale", "LCGK", 35.2358, 33.7198, "09", 90.6, 9392)],
    "sinai": [("Fayed", "FAY", 30.3292, 32.2671, "09", 89.7, 11887), ("Al Rahmaniyah", "RAH", 31.0434, 30.6646, "16", 160.3, 9464)],
    "kola": [("Luostari", "LUO", 69.4003, 30.9855, "01", 28.7, 8110), ("Koshka Yavr", "KYV", 69.2510, 31.1950, "36", 18.6, 11791), ("Severomorsk-2", "SV2", 69.0140, 33.2937, "15", 163.4, 7782),
             ("Poduzhemye", "PDZ", 64.9186, 34.2646, "09", 99.3, 8232)],
    "iraq": [*IRAQI_DESERT, ("Jalibah", "JLB", 30.5456, 46.6043, "12", 119.6, 9983)],
    "germany": [("Sperenberg", "SPB", 52.1369, 13.3059, "09", 94.3, 8117), ("Bruggen", "ETUR", 51.1997, 6.1322, "09", 84.2, 8073), ("Hopsten", "ETNP", 52.3399, 7.5417, "01", 6.7, 8906),
                ("Pferdsfeld", "ETSP", 49.8552, 7.6050, "09", 85.8, 9885), ("Damgarten", "DMG", 54.2643, 12.4449, "07", 69.6, 8178)],
}


# ---------------- downloads ----------------

def download(url, path):
    if not os.path.exists(path):
        for attempt in range(5):
            try:
                urllib.request.urlretrieve(url, path + ".part")
                break
            except OSError as error:
                if attempt == 4:
                    raise SystemExit(f"{url}: {error}")
        os.rename(path + ".part", path)


def tile_name(latitude, longitude):
    return f"{'N' if latitude >= 0 else 'S'}{abs(latitude):02}", f"{'E' if longitude >= 0 else 'W'}{abs(longitude):03}"


class Tiles:
    """Squares of one degree. There is none where there is only the ocean."""

    def __init__(self, cache, theatre):
        self.folder = os.path.join(cache, "dem")
        os.makedirs(self.folder, exist_ok=True)
        listing = os.path.join(cache, "tileList.txt")
        download(f"{DEM}/tileList.txt", listing)
        with open(listing, encoding="utf-8") as lines:
            known = set(lines.read().split())
        self.places, wanted = [], []
        for latitude in range(math.floor(theatre.south), math.ceil(theatre.north)):
            for longitude in range(math.floor(theatre.west), math.ceil(theatre.east)):
                north, east = tile_name(latitude, longitude)
                full = f"Copernicus_DSM_COG_30_{north}_00_{east}_00"
                if f"{full}_DEM" in known:
                    self.places.append((latitude, longitude))
                    wanted.append((f"{DEM}/{full}_DEM/{full}_DEM.tif", self.path(latitude, longitude)))
                    wanted.append((f"{DEM}/{full}_DEM/AUXFILES/{full}_WBM.tif", self.path(latitude, longitude, "_water")))
        with concurrent.futures.ThreadPoolExecutor(16) as pool:
            list(pool.map(lambda item: download(*item), wanted))
        self.recent = {}

    def path(self, latitude, longitude, suffix=""):
        return os.path.join(self.folder, "_".join(tile_name(latitude, longitude)) + suffix + ".tif")

    def read(self, latitude, longitude, suffix=""):
        """The values, the longitudes of the columns and the latitudes of the rows."""
        with rasterio.open(self.path(latitude, longitude, suffix)) as tile:
            left, top, across, down = tile.transform.c, tile.transform.f, tile.transform.a, tile.transform.e
            return tile.read(1), left + (numpy.arange(tile.width) + 0.5) * across, top + (numpy.arange(tile.height) + 0.5) * down

    def height_m(self, longitude, latitude):
        # a tile begins half a point before its degree
        place = (math.floor(latitude - 0.0004), math.floor(longitude + 0.0004))
        if place not in self.places:
            return 0.0
        if place not in self.recent:
            self.recent[place] = self.read(*place)
        values, longitudes, latitudes = self.recent[place]
        return float(values[numpy.abs(latitudes - latitude).argmin(), numpy.abs(longitudes - longitude).argmin()])


# ---------------- heights ----------------

class Grid:
    """Heights on a regular grid of the flat metres of the chart, row by row from the south."""

    def __init__(self, theatre):
        self.cell_m = theatre.cell_m
        west_m, south_m = theatre.flat(theatre.west, theatre.south)
        east_m, north_m = theatre.flat(theatre.east, theatre.north)
        self.west_m, self.south_m = (math.floor(edge / self.cell_m) * self.cell_m for edge in (west_m, south_m))
        self.columns = math.ceil((east_m - self.west_m) / self.cell_m) + 1
        self.rows = math.ceil((north_m - self.south_m) / self.cell_m) + 1
        shape = (self.rows, self.columns)
        self.total, self.count = numpy.zeros(shape), numpy.zeros(shape)
        self.lowest, self.highest = numpy.full(shape, numpy.inf), numpy.full(shape, -numpy.inf)

    def add(self, theatre, values, longitudes, latitudes):
        """A height belongs to the point of the grid it is nearest to."""
        columns = numpy.floor((theatre.flat(longitudes, 0.0)[0] - self.west_m) / self.cell_m + 0.5).astype(int)
        rows = numpy.floor((theatre.flat(0.0, latitudes)[1] - self.south_m) / self.cell_m + 0.5).astype(int)
        inside_x, inside_y = (columns >= 0) & (columns < self.columns), (rows >= 0) & (rows < self.rows)
        if not inside_x.any() or not inside_y.any():
            return
        values = values[inside_y][:, inside_x].astype(float)
        columns, rows = columns[inside_x], rows[inside_y]
        first_x, first_y = (numpy.flatnonzero(numpy.r_[True, numpy.diff(places) != 0]) for places in (columns, rows))
        there = numpy.ix_(rows[first_y], columns[first_x])
        gathered = lambda operation, source: operation.reduceat(operation.reduceat(source, first_y, 0), first_x, 1)
        self.total[there] += gathered(numpy.add, values)
        self.count[there] += gathered(numpy.add, numpy.ones_like(values))
        self.lowest[there] = numpy.minimum(self.lowest[there], gathered(numpy.minimum, values))
        self.highest[there] = numpy.maximum(self.highest[there], gathered(numpy.maximum, values))

    def heights(self):
        """The mean of the ground around each point; where the ground is higher there than around, a ridge, up to the highest, and where it is lower, a
        valley, down to the lowest. Measured in the Caucasus over 344 lines of sight from valleys, against the 90 m heights, with cells of 500 m: with the
        mean alone what a radar sees comes 640 m too low half of the time, with this 15 m; and in one case of ten the floor of a valley, which was 61 m too
        high or more, is 26 m too high or more."""
        is_known = self.count > 0
        mean = numpy.where(is_known, self.total / numpy.maximum(self.count, 1), 0.0)
        lowest, highest = numpy.where(is_known, self.lowest, 0.0), numpy.where(is_known, self.highest, 0.0)
        padded = numpy.pad(mean, 1, mode="edge")
        around = (padded[:-2, 1:-1] + padded[2:, 1:-1] + padded[1:-1, :-2] + padded[1:-1, 2:]) / 4
        ridge = numpy.clip((mean - around) / (0.2 * (highest - lowest) + 1), -1, 1)
        return mean + numpy.maximum(ridge, 0) * (highest - mean) - numpy.maximum(-ridge, 0) * (mean - lowest)


def level_runways(grid, heights, tiles, theatre, airfields):
    """An airfield in a valley must not lie under the average of its mountains: the cells of a runway take its own height, and those of the last two
    kilometres before it are not higher than the ground under the axis."""
    for airfield in airfields:
        for runway in airfield["runways"]:
            half_m = runway["length_ft"] * METRES_PER_FOOT / 2
            sine, cosine = (function(math.radians(runway["heading"])) for function in (math.sin, math.cos))
            on_runway = {}
            for along_m in numpy.arange(-half_m - 2000, half_m + 2001, 100):
                latitude = runway["latitude"] + along_m * cosine / 60 / METRES_PER_NM
                longitude = runway["longitude"] + along_m * sine / 60 / METRES_PER_NM / math.cos(math.radians(latitude))
                east_m, north_m = theatre.flat(longitude, latitude)
                column, row = int((east_m - grid.west_m) // grid.cell_m), int((north_m - grid.south_m) // grid.cell_m)
                if not (0 <= column < grid.columns - 1 and 0 <= row < grid.rows - 1):
                    continue
                ground_m = tiles.height_m(longitude, latitude)
                for corner in ((row, column), (row, column + 1), (row + 1, column), (row + 1, column + 1)):
                    if abs(along_m) <= half_m:
                        on_runway.setdefault(corner, []).append(ground_m)
                    else:
                        heights[corner] = min(heights[corner], ground_m)
            for corner, grounds_m in on_runway.items():
                heights[corner] = sum(grounds_m) / len(grounds_m)


# ---------------- coast ----------------

def ocean_mask(theatre, tiles):
    """1 where the ocean is, from the north, and what turns its columns and rows into flat metres."""
    # nearer to the pole, a degree of longitude is short
    across = MASK_PER_DEGREE // (2 if theatre.north > 60 else 1)
    left, top = theatre.west, theatre.north
    width, height = round((theatre.east - theatre.west) * across), round((theatre.north - theatre.south) * MASK_PER_DEGREE)
    is_ocean = numpy.ones((height, width), dtype=numpy.uint8)
    for latitude, longitude in tiles.places:
        values, longitudes, latitudes = tiles.read(latitude, longitude, "_water")
        first_column, first_row = round((longitude - left) * across), round((top - latitude - 1) * MASK_PER_DEGREE)
        columns, rows = numpy.arange(first_column, first_column + across), numpy.arange(first_row, first_row + MASK_PER_DEGREE)
        columns, rows = columns[(columns >= 0) & (columns < width)], rows[(rows >= 0) & (rows < height)]
        if len(columns) and len(rows):
            source_x = numpy.abs((left + (columns + 0.5) / across)[:, None] - longitudes).argmin(1)
            source_y = numpy.abs((top - (rows + 0.5) / MASK_PER_DEGREE)[:, None] - latitudes).argmin(1)
            is_ocean[numpy.ix_(rows, columns)] = values[numpy.ix_(source_y, source_x)] == OCEAN
    west_m, north_m = theatre.flat(left, top)
    step_x = 60 * math.cos(math.radians(theatre.origin[0])) * METRES_PER_NM / across
    step_y = 60 * METRES_PER_NM / MASK_PER_DEGREE
    return is_ocean, Affine(step_x, 0, west_m, 0, -step_y, north_m)


def without_stairs(ring, transform):
    """The edge of points of the mask, in flat metres: through the middle of the sides of the points instead of around their corners."""
    corners = numpy.asarray(ring.coords)
    sides = numpy.diff(corners, axis=0)
    lengths = numpy.abs(sides).sum(axis=1).astype(int)
    starts = numpy.repeat(corners[:-1], lengths, axis=0)
    walked = numpy.arange(lengths.sum()) - numpy.repeat(numpy.cumsum(lengths) - lengths, lengths)
    middles = starts + numpy.repeat(sides / lengths[:, None], lengths, axis=0) * (walked + 0.5)[:, None]
    middles = (middles + numpy.roll(middles, 1, axis=0)) / 2
    return numpy.column_stack(transform @ (middles[:, 0], middles[:, 1])) if len(middles) > 3 else []


def ocean(theatre, tiles, airfields):
    is_ocean, transform = ocean_mask(theatre, tiles)
    smallest_m2 = theatre.island_km2 * 1e6
    point_m2 = abs(transform.a * transform.e)
    seas = []
    for shape, _ in rasterio.features.shapes(is_ocean, mask=is_ocean == 1):
        sea = shapely.geometry.shape(shape)
        # ports, lagoons and rivers cut off by a bridge go
        if sea.area * point_m2 >= max(smallest_m2, 2e6):
            islands = [island for island in sea.interiors if shapely.Polygon(island).area * point_m2 >= smallest_m2]
            seas.append(shapely.make_valid(shapely.Polygon(without_stairs(sea.exterior, transform), [without_stairs(island, transform) for island in islands])).simplify(theatre.coast_m))
    if not seas:
        return shapely.MultiPolygon()
    # a runway beside the water stays on the ground, whatever was simplified there
    runways = []
    for runway in (runway for airfield in airfields for runway in airfield["runways"]):
        (east_m, north_m), turn, half_m = theatre.flat(runway["longitude"], runway["latitude"]), math.radians(runway["heading"]), runway["length_ft"] * METRES_PER_FOOT / 2
        across_m, along_m = math.sin(turn) * half_m, math.cos(turn) * half_m
        runways.append(shapely.LineString([(east_m - across_m, north_m - along_m), (east_m + across_m, north_m + along_m)]).buffer(150, cap_style="square"))
    return shapely.union_all([shapely.make_valid(sea) for sea in seas]).difference(shapely.union_all(runways))


def polygons_of(shape):
    return [part for part in shapely.get_parts(shape) if part.geom_type == "Polygon" and not part.is_empty]


def pieces(sea, side_m):
    """The sea in squares without islands: a square with one is cut through it. They overlap by a kilometre, so that no line shows between two of them once
    a recording has bent the chart onto its own map."""
    if sea.is_empty:
        return []
    left, bottom, right, top = sea.bounds
    todo = [(left + side_m * i, bottom + side_m * j, left + side_m * (i + 1), bottom + side_m * (j + 1))
            for i in range(math.ceil((right - left) / side_m)) for j in range(math.ceil((top - bottom) / side_m))]
    shapely.prepare(sea)
    done = []
    while todo:
        west, south, east, north = todo.pop()
        found = polygons_of(sea.intersection(shapely.box(west - 500, south - 500, east + 500, north + 500)))
        holes = [island for part in found for island in part.interiors]
        is_heavy = any(len(part.exterior.coords) > MOST_CORNERS for part in found)
        if (holes or is_heavy) and max(east - west, north - south) > 3000:
            # through the middle of the largest island, not too close to an edge
            middle = max(map(shapely.Polygon, holes), key=lambda island: island.area).centroid if holes else shapely.box(west, south, east, north).centroid
            if east - west >= north - south:
                cut = min(max(middle.x, west + (east - west) * 0.2), east - (east - west) * 0.2)
                todo += [(west, south, cut, north), (cut, south, east, north)]
            else:
                cut = min(max(middle.y, south + (north - south) * 0.2), north - (north - south) * 0.2)
                todo += [(west, south, east, cut), (west, cut, east, north)]
        else:
            # what is left of an island in so small a square is drawn as sea; its coast is still there
            done += [shapely.Polygon(part.exterior) for part in found if part.area > 1e4]
    return done


def coast_lines(sea, theatre):
    """The edges of the sea, without those of the theatre."""
    west_m, south_m = theatre.flat(theatre.west, theatre.south)
    east_m, north_m = theatre.flat(theatre.east, theatre.north)
    inside = shapely.box(west_m + 400, south_m + 400, east_m - 400, north_m - 400)
    edges = sea.boundary.intersection(inside)
    if edges.is_empty:
        return []
    lines = shapely.line_merge(shapely.MultiLineString([line for line in shapely.get_parts(edges) if line.geom_type == "LineString"]))
    return list(shapely.get_parts(lines))


# ---------------- airfields ----------------

KIND = r"(Airport|Air Base|Airbase|Airfield|Air Field|Aerodrome|Air Force Base|Air Force Station|Air Station|AFB|Naval Air Base|Army Airfield)"
SHORTENED = re.compile(r"\s*(\(.*|/.*| [-–] .*|, .*|\b((International|Intl|Domestic|Regional|Municipal|Executive|Civil|Army|Naval|Military)\s+)*" + KIND + r"\b.*)", re.IGNORECASE)


def short_name(name):
    # in plain letters, as DCS writes them
    plain = unicodedata.normalize("NFKD", name.translate(str.maketrans("ıøØłŁđæ–", "ioOlLda-"))).encode("ascii", "ignore").decode()
    return SHORTENED.sub("", re.sub(r"^(RAF|RNAS|MOD|MoD|PAF)\s+", "", plain)).strip(" -") or plain


def is_runway_end(ident):
    return re.fullmatch(r"\d{1,2}[LCR]?", ident or "") is not None and 1 <= int(re.match(r"\d+", ident)[0]) <= 36


def runway_of(row, airport, variation_deg):
    if not is_runway_end(row["le_ident"]) or not row["length_ft"] or row["surface"].upper().startswith(("WAT", "TURF", "GRASS", "GRS")):
        return None
    first = row["le_ident"].zfill(3 if row["le_ident"][-1].isalpha() else 2)
    number, side = int(first[:2]), first[2:]
    length_ft = float(row["length_ft"])
    ends = [row[key] for key in ("le_longitude_deg", "le_latitude_deg", "he_longitude_deg", "he_latitude_deg")]
    longitude, latitude, heading = float(airport["longitude_deg"]), float(airport["latitude_deg"]), None
    if all(ends):
        ends = [float(end) for end in ends]
        north_m = (ends[3] - ends[1]) * 60 * METRES_PER_NM
        east_m = (ends[2] - ends[0]) * 60 * METRES_PER_NM * math.cos(math.radians(ends[1]))
        between_ft = math.hypot(east_m, north_m) / METRES_PER_FOOT
        # otherwise one of the ends is somewhere else
        if abs(between_ft - length_ft) < 0.15 * length_ft:
            longitude, latitude = (ends[0] + ends[2]) / 2, (ends[1] + ends[3]) / 2
            heading = math.degrees(math.atan2(east_m, north_m)) % 360
    expected = (number * 10 + variation_deg) % 360
    turned = lambda one, other: abs((one - other + 180) % 360 - 180)
    if heading is None and row["le_heading_degT"]:
        heading = float(row["le_heading_degT"])
    # ends written the wrong way round
    if heading is not None and turned(heading, expected) > 120:
        heading = (heading + 180) % 360
    if heading is None or turned(heading, expected) > 25:
        heading = expected
    other = f"{(number + 17) % 36 + 1:02}" + {"L": "R", "R": "L"}.get(side, side)
    return {"longitude": longitude, "latitude": latitude, "length_ft": length_ft, "heading": heading, "ends": (first, other), "is_closed": row["closed"] == "1"}


def runways_of(rows, airport, variation_deg):
    found = [runway for runway in (runway_of(row, airport, variation_deg) for row in rows) if runway]
    # all of them are, in an airfield that was closed
    found = [runway for runway in found if not runway["is_closed"]] or found
    found.sort(key=lambda runway: -runway["length_ft"])

    def is_same(one, other):
        north_m = (one["latitude"] - other["latitude"]) * 111_120
        east_m = (one["longitude"] - other["longitude"]) * 111_120 * math.cos(math.radians(one["latitude"]))
        return math.hypot(east_m, north_m) < 90 and abs((one["heading"] - other["heading"] + 90) % 180 - 90) < 5

    kept = []
    for runway in found:
        # some are written twice, under a former name
        if runway["length_ft"] >= max(2900, 0.45 * found[0]["length_ft"]) and not any(is_same(runway, other) for other in kept):
            kept.append(runway)
    return kept


def airfields_of(cache, key, theatre, tiles, variation_at):
    for name in ("airports", "runways"):
        download(f"{AIRPORTS}/{name}.csv", os.path.join(cache, f"{name}.csv"))
    rows_of = {}
    with open(os.path.join(cache, "runways.csv"), encoding="utf-8") as file:
        for row in csv.DictReader(file):
            rows_of.setdefault(row["airport_ident"], []).append(row)
    west, south, east, north = theatre.airfield_bounds
    airfields, without_runway = [], []
    with open(os.path.join(cache, "airports.csv"), encoding="utf-8") as file:
        for airport in csv.DictReader(file):
            ident, longitude, latitude = airport["ident"], float(airport["longitude_deg"]), float(airport["latitude_deg"])
            is_known = ident in theatre.also or ident in theatre.names
            is_candidate = is_known or not theatre.is_complete and ident not in theatre.never and airport["type"] in ("medium_airport", "large_airport")
            if not is_candidate or not (west < longitude < east and south < latitude < north):
                continue
            runways = runways_of(rows_of.get(ident, []), airport, variation_at(longitude, latitude))
            if not runways:
                without_runway.append(f"{ident} {airport['name']}")
                continue
            if not is_known and runways[0]["length_ft"] < theatre.least_runway_ft:
                continue
            given = theatre.names.get(ident)
            name, code = given if isinstance(given, tuple) else (given, None)
            code = code or next((text for text in (airport["icao_code"], airport["gps_code"], ident) if re.fullmatch(r"[A-Z0-9]{3,4}", text or "")), None)
            airfields.append({"name": name or short_name(airport["name"]), "code": code or re.sub(r"[^A-Z]", "", airport["name"].upper())[:3], "runways": runways,
                              "elevation_ft": float(airport["elevation_ft"]) if airport["elevation_ft"] else None})
    for name, code, latitude, longitude, first, heading, length_ft in UNLISTED.get(key, []):
        ends = (first, f"{(int(first) + 17) % 36 + 1:02}")
        runway = {"longitude": longitude, "latitude": latitude, "length_ft": length_ft, "heading": heading, "ends": ends}
        airfields.append({"name": name, "code": code, "elevation_ft": None, "runways": [runway]})
    codes = [airfield["code"] for airfield in airfields]
    assert len(set(codes)) == len(codes), sorted(code for code in codes if codes.count(code) > 1)
    for airfield in airfields:
        main = airfield["runways"][0]
        ground_ft = tiles.height_m(main["longitude"], main["latitude"]) / METRES_PER_FOOT
        listed_ft = airfield["elevation_ft"]
        # the list has errors, or the height of the other end; the ground gives Kutaisi the 148 ft that DCS has, the list 223
        if listed_ft is None or abs(listed_ft - ground_ft) > 40:
            airfield["elevation_ft"] = ground_ft
    if without_runway:
        print(f"  no runway known: {'; '.join(without_runway)}")
    return sorted(airfields, key=lambda airfield: airfield["name"])


# ---------------- magnetic variation ----------------

def variation_deg(longitude, latitude, year):
    east, north, _ = ppigrf.igrf(longitude, latitude, 0, datetime.datetime(year, 1, 1))
    return math.degrees(math.atan2(float(east.squeeze()), float(north.squeeze())))


# ---------------- files ----------------

def nautical(points):
    return "[" + ", ".join(f"({east / METRES_PER_NM:.2f}, {north / METRES_PER_NM:.2f})" for east, north in points) + "]"


def runway_text(name, heading, runway, elevation_ft):
    return f'(name: "{name}", true_heading_deg: {heading % 360:.1f}, length_ft: {runway["length_ft"]:.1f}, glide_path_deg: 3.0, decision_altitude_ft: {elevation_ft + 200:.1f})'


def airfield_text(theatre, airfield):
    ends = []
    elevation_ft = round(airfield["elevation_ft"])
    for runway in airfield["runways"]:
        east_m, north_m = theatre.flat(runway["longitude"], runway["latitude"])
        centre = f"({east_m / METRES_PER_NM:.3f}, {north_m / METRES_PER_NM:.3f})"
        ends += [(centre, runway_text(name, runway["heading"] + turn, runway, elevation_ft)) for name, turn in zip(runway["ends"], (0, 180))]
    others = ", ".join(f"(centre: {centre}, runway: {text})" for centre, text in ends[1:])
    return f'            (name: "{airfield["name"]}", code: "{airfield["code"]}", position: {ends[0][0]}, elevation_ft: {elevation_ft:.1f}, runway: {ends[0][1]}, other_runways: [{others}]),'


def make(cache, key):
    theatre = THEATRES[key]
    print(theatre.name, flush=True)
    tiles = Tiles(cache, theatre)
    latitude_0, longitude_0 = theatre.origin
    airfields = airfields_of(cache, key, theatre, tiles, lambda longitude, latitude: variation_deg(longitude, latitude, theatre.year))

    grid = Grid(theatre)
    for place in tiles.places:
        grid.add(theatre, *tiles.read(*place))
    heights = grid.heights()
    level_runways(grid, heights, tiles, theatre, airfields)
    heights = numpy.rint(heights).astype(int)
    assert heights.min() > -LIFT_M and heights.max() < 9000
    os.makedirs(OUTPUT, exist_ok=True)
    picture = os.path.join(OUTPUT, f"{key}.png")
    # as a picture to look at: the north first
    Image.fromarray((heights[::-1] + LIFT_M).astype(numpy.uint16)).save(picture, optimize=True)

    sea = ocean(theatre, tiles, airfields)
    seas, coasts = pieces(sea, 150_000), coast_lines(sea, theatre)
    at = lambda longitude, latitude, year=theatre.year: variation_deg(longitude, latitude, year)
    east_slope = (at(longitude_0 + 3, latitude_0) - at(longitude_0 - 3, latitude_0)) / 6
    north_slope = (at(longitude_0, latitude_0 + 2) - at(longitude_0, latitude_0 - 2)) / 4
    # over the years that missions are set in
    first_year, last_year = (theatre.year - 5, theatre.year + 5) if theatre.year < 1980 else (1980, 2020)
    yearly = (at(longitude_0, latitude_0, last_year) - at(longitude_0, latitude_0, first_year)) / (last_year - first_year)
    lines = [
        "// Made by tools/make_theatres.py: do not edit. Coast and heights from Copernicus DEM GLO-90 (see NOTICE), airfields from OurAirports. Nautical",
        "// miles east and north of the origin. Glide paths of 3 degrees and decision heights of 200 ft are assumed. In use at first: the longest runway.",
        "(",
        "    // Degrees east at the origin (`variation_deg`) are those of IGRF for this year; they change with the place and the year.",
        f"    variation: (year: {theatre.year}, per_degree_east: {east_slope:.3f}, per_degree_north: {north_slope:.3f}, per_year: {yearly:.3f}),",
        f"    // Grey levels of {key}.png are metres above {-LIFT_M} m. Its last row and its first column stand here, in flat metres.",
        f"    heights: (west_m: {grid.west_m:.1f}, south_m: {grid.south_m:.1f}, cell_m: {grid.cell_m:.1f}),",
        "    chart: (",
        f'        name: "{theatre.name}",',
        f"        origin_latitude: {latitude_0},",
        f"        origin_longitude: {longitude_0},",
        f"        variation_deg: {at(longitude_0, latitude_0):.2f},",
        "        // overlapping pieces without islands",
        "        sea: [",
        *(f"            {nautical(piece.exterior.coords[:-1])}," for piece in seas),
        "        ],",
        "        coast: [",
        *(f"            {nautical(line.coords)}," for line in coasts),
        "        ],",
        "        airfields: [",
        *(airfield_text(theatre, airfield) for airfield in airfields),
        "        ],",
        "    ),",
        ")",
    ]
    with open(os.path.join(OUTPUT, f"{key}.ron"), "w", encoding="utf-8", newline="\n") as file:
        file.write("\n".join(lines) + "\n")
    corners = sum(len(piece.exterior.coords) for piece in seas)
    print(f"  {grid.columns} by {grid.rows} heights, {os.path.getsize(picture) / 1e6:.2f} MB; {len(airfields)} airfields; "
          f"sea: {len(seas)} pieces, {corners} corners; coast: {len(coasts)} lines, {sum(len(line.coords) for line in coasts)} corners", flush=True)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    for theatre_key in sys.argv[2:] or THEATRES:
        make(sys.argv[1], theatre_key)
