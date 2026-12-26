"""Writes samples/senaki.acmi and samples/senaki.sight.csv from samples/senaki.terrain.

The traffic is that of the mock-ups: the pictures in docs/mockups show it at 09:42:18, 300 s after the start.
Everything is invented, the terrain included. Run it from the root: python3 tools/make_samples.py
"""
import math, struct

NM, FT, KT = 1852.0, 0.3048, 1852 / 3600
LAT0, LON0 = 42.24, 42.05  # flat (0, 0)
START, LENGTH, STEP, SHOWN = "2026-12-24T09:37:18Z", 900, 2, 300
EARTH = 2 * 8494667.0  # twice 4/3 of the Earth's radius, in metres

raw = open("samples/senaki.terrain", "rb").read()
assert raw[:8] == b"WCTERR01"
COLUMNS, ROWS, WEST, SOUTH, CELL = struct.unpack("<IIddd", raw[8:40])
HEIGHTS = struct.unpack(f"<{COLUMNS * ROWS}h", raw[40:])


def height(east, north):
    """Bilinear, clamped to the edges; metres."""
    u = min(max((east - WEST) / CELL, 0.0), COLUMNS - 1.001)
    v = min(max((north - SOUTH) / CELL, 0.0), ROWS - 1.001)
    i, j = int(u), int(v)
    u, v, k = u - i, v - j, j * COLUMNS + i
    low = HEIGHTS[k] * (1 - u) + HEIGHTS[k + 1] * u
    high = HEIGHTS[k + COLUMNS] * (1 - u) + HEIGHTS[k + COLUMNS + 1] * u
    return low * (1 - v) + high * v


def lowest_visible(radar, east, north, step=CELL):
    """Lowest altitude a radar (east, north, antenna altitude) sees above a point."""
    distance = math.hypot(east - radar[0], north - radar[1])
    slope, walked = -math.inf, step
    while walked < distance:
        part = walked / distance
        ground = height(radar[0] + (east - radar[0]) * part, radar[1] + (north - radar[1]) * part)
        slope = max(slope, (ground - walked * walked / EARTH - radar[2]) / walked)
        walked += step
    seen = radar[2] + slope * distance + distance * distance / EARTH if slope > -math.inf else -math.inf
    return max(height(east, north), seen), distance


def site(east, north, mast):
    return (east * NM, north * NM, height(east * NM, north * NM) + mast)


def flat(lat, lon):
    return (lon - LON0) * 60 * math.cos(math.radians(LAT0)), (lat - LAT0) * 60


SENAKI, KOBULETI = (0.0, 0.0), flat(41.93, 41.863)
ZUGDIDI, GUDAUTA = flat(42.51, 41.87), flat(43.104, 40.579)

# id, name shown in the mock-ups, type, side, east and north in NM at 09:42:18, heading, knots, feet, feet a minute, squawk
FLIGHTS = [
    (0x101, "Enfield 1-1", "F-16C_50", "Blue", -15, 13, 96, 430, 18000, 0, "4201"),
    (0x102, "Dodge 1-1", "F-16C_50", "Blue", 23, 13, 226, 380, 14000, 0, "4212"),
    (0x103, "Herky 5-1", "C-130", "Blue", 25, -8, 302, 270, 14000, 0, "4223"),
    (0x104, "Hawg 4-1", "A-10C_2", "Blue", -15.8, -21.5, 69, 165, 2600, -880, "4234"),
    (0x105, "Uzi 3-1", "M-2000C", "Blue", -21, -23.5, 69, 210, 4300, -1100, "4245"),
    (0x106, "Colt 2-1", "FA-18C_hornet", "Blue", -38, -13, 122, 340, 9600, -1500, "4256"),
    (0x107, "Chevy 4-1", "F-14B", "Blue", -62, -17, 72, 410, 21000, 0, "4267"),
    (0x108, "Pontiac 2-1", "F-15ESE", "Blue", 47, 29, 236, 450, 22000, -900, "4210"),
    (0x109, "Springfield 7-1", "C-27J", "Blue", 41, -27, 292, 360, 11000, 0, "4221"),
    (0x10A, "Springfield 3-1", "AV8BNA", "Blue", -9, -41, 243, 330, 12000, 900, "4232"),
    (0x10B, "Ford 6-1", "A-10C_2", "Blue", 9, -35, 158, 210, 8000, 0, "4243"),
    (0x10C, "Texaco 1-1", "KC-135", "Blue", -58, 20, 18, 390, 24000, 0, "4301"),
    (0x10D, "Magic 1-1", "E-3A", "Blue", 56, -7, 200, 360, 30000, 0, "4302"),
    (0x10E, "Raven 7-1", "UH-60A", "Blue", 5, 9, 152, 110, 1500, 0, "4303"),
    (0x201, "Red 33", "MiG-29S", "Red", -21, 42, 168, 480, 24000, 0, ""),
    (0x202, "Red 41", "Su-24M", "Red", -3, 33, 205, 300, 9000, 0, ""),
    (0x203, "Red 47", "Yak-52", "Red", 27, 40, 190, 260, 8500, 0, ""),
    (0x204, "Red 61", "Mi-24P", "Red", 16, 32, 205, 130, 2600, 0, ""),
    (0x205, "Red 62", "Ka-50", "Red", -21, 21, 140, 0, 600, 0, ""),
    (0x206, "Red 27", "Su-27", "Red", -60, 42, 12, 460, 20000, 0, ""),
]
HELICOPTERS = {"UH-60A", "Mi-24P", "Ka-50"}
# landing flights: the runway's centre, half its length and how far past the threshold the glide path meets it (50 ft / tan 3°)
LANDS = {0x104: KOBULETI, 0x105: KOBULETI}
HALF_RUNWAY, TOUCHDOWN = 7870 / 2 * FT / NM, 954 * FT / NM
SETTLES = 60  # seconds in which a pilot who is talked down takes back two thirds of a deviation
# comes by the overhead: down the axis at 1500 ft and 350 kt, a break over the runway, downwind, and a turn to a short final
BREAKS = {0x106: KOBULETI}
RUNWAY_HEADING, PATTERN_FEET, GRAVITY = 69, 1500, 9.80665


def overhead(flight, field, tick=0.05):
    """Where that flight is from SHOWN until it lands: a list of (time, east, north, metres, heading), one every `tick`."""
    _, _, _, _, east, north, heading, speed, feet, climb, _ = flight
    ahead = (math.sin(math.radians(RUNWAY_HEADING)), math.cos(math.radians(RUNWAY_HEADING)))
    touchdown = tuple(field[i] * NM - ahead[i] * (HALF_RUNWAY - TOUCHDOWN) * NM for i in (0, 1))
    ground = height(*touchdown) / FT
    east, north, speed, pattern = east * NM, north * NM, speed * KT, ground + PATTERN_FEET
    t, leg, way = SHOWN, "joining", []
    while True:
        way.append((t, east, north, feet * FT, heading % 360))
        along = (east - touchdown[0]) * ahead[0] + (north - touchdown[1]) * ahead[1]  # metres past the touchdown point
        left = (north - touchdown[1]) * ahead[0] - (east - touchdown[0]) * ahead[1]  # of the axis
        turn, wanted, sink = 0.0, speed, 0.0  # degrees a second to the left, m/s, feet a second
        if leg == "joining":
            # 25 degrees of bank to roll out on the axis
            radius, angle = speed ** 2 / (GRAVITY * math.tan(math.radians(25))), heading - RUNWAY_HEADING
            sink = 1500 / 60 if t < SHOWN + 60 else 1750 / 60
            if left <= radius * (1 - math.cos(math.radians(angle))):
                turn = min(math.degrees(speed / radius), angle / tick)
            leg = "initial" if angle < 1e-6 else leg
        elif leg == "initial":
            wanted, sink = 350 * KT, 1750 / 60
            # what the turn left of a deviation is taken back slowly
            heading = RUNWAY_HEADING + math.degrees(math.atan2(left, 2000.0))
            leg = "break" if along >= (HALF_RUNWAY - TOUCHDOWN) * NM else leg
        elif leg == "break":
            # 3.5 g at first, less as it slows down
            turned = RUNWAY_HEADING - heading
            load = 3.5 - 1.6 * turned / 180
            turn, wanted = min(math.degrees(GRAVITY * math.sqrt(load ** 2 - 1) / speed), (180 - turned) / tick), 230 * KT
            if turned >= 180 - 1e-6:
                leg, width = "downwind", left
        elif leg == "downwind":
            wanted = 180 * KT
            leg = "base" if along <= -NM else leg
        else:
            wanted = 145 * KT
            turned = RUNWAY_HEADING - heading - 180
            turn = min(math.degrees(speed / (width / 2)), (180 - turned) / tick) if turned < 180 - 1e-6 else 0.0
            to_fly = -along if turned >= 180 - 1e-6 else math.pi * width / 2 * (180 - turned) / 180 + NM
            if to_fly <= 0:
                return way
            sink = max(feet - ground, 0) / (to_fly / speed)
        braking = {"break": 4.0, "downwind": 1.5}.get(leg, 1.0)
        speed += max(-braking * tick, min(1.0 * tick, wanted - speed))
        feet = max(feet - sink * tick, pattern if leg in ("joining", "initial") else ground)
        heading -= turn * tick
        east, north = east + math.sin(math.radians(heading)) * speed * tick, north + math.cos(math.radians(heading)) * speed * tick
        t += tick


def state(flight, t):
    ident, _, kind, _, east, north, heading, speed, feet, climb, _ = flight
    if ident in BREAKS and t > SHOWN:
        way = WAYS[ident]
        place = round((t - SHOWN) / (way[1][0] - way[0][0]))
        return *way[min(place, len(way) - 1)][1:], place >= len(way) - 1
    travelled = speed * (t - SHOWN) / 3600
    east, north = east + math.sin(math.radians(heading)) * travelled, north + math.cos(math.radians(heading)) * travelled
    feet += climb * (t - SHOWN) / 60
    if ident in LANDS:
        field, along = LANDS[ident], (math.sin(math.radians(heading)), math.cos(math.radians(heading)))
        touchdown = tuple(field[i] - along[i] * (HALF_RUNWAY - TOUCHDOWN) for i in (0, 1))
        ground_feet = height(touchdown[0] * NM, touchdown[1] * NM) / FT
        to_go = (touchdown[0] - east) * along[0] + (touchdown[1] - north) * along[1]
        if to_go <= 0:
            return touchdown[0] * NM, touchdown[1] * NM, ground_feet * FT, heading, True
        if t > SHOWN:
            # what is off the final at the moment of the mock-ups fades until the runway
            left = math.exp((SHOWN - t) / SETTLES)
            aside = (east - touchdown[0]) * along[1] - (north - touchdown[1]) * along[0]
            east, north = east - aside * (1 - left) * along[1], north + aside * (1 - left) * along[0]
            path = lambda miles: ground_feet + miles * NM * math.tan(math.radians(3)) / FT
            high = flight[8] - path(to_go + travelled)
            feet = path(to_go) + high * left
            return east * NM, north * NM, feet * FT, heading, False
    ground = height(east * NM, north * NM)
    # the Mi-24P follows the bottom of its valley
    altitude = ground + 120 if kind == "Mi-24P" else max(feet * FT, ground + 150)
    return east * NM, north * NM, altitude, heading, False


WAYS = {flight[0]: overhead(flight, BREAKS[flight[0]]) for flight in FLIGHTS if flight[0] in BREAKS}


def bank(flight, t, tick=0.5):
    """Degrees, right wing down is positive: what a level turn needs at that speed."""
    before, after = state(flight, max(t - tick, 0)), state(flight, t + tick)
    if before[4] or after[4]:
        return 0.0
    speed = math.hypot(after[0] - before[0], after[1] - before[1]) / (t + tick - max(t - tick, 0))
    turn = math.radians((after[3] - before[3] + 180) % 360 - 180) / (t + tick - max(t - tick, 0))
    return math.degrees(math.atan(speed * turn / GRAVITY))


def position(east, north, altitude, heading, roll=0.0):
    latitude, longitude = LAT0 + north / NM / 60, LON0 + east / NM / (60 * math.cos(math.radians(LAT0)))
    return f"T={longitude - 41:.7f}|{latitude - 42:.7f}|{altitude:.1f}|{round(roll, 1) or 0}|0|{heading:.1f}|{east:.1f}|{north:.1f}|{heading:.1f}"


def write_recording():
    lines = [
        "FileType=text/acmi/tacview", "FileVersion=2.2",
        f"0,ReferenceTime={START}", "0,ReferenceLongitude=41", "0,ReferenceLatitude=42",
        "0,Title=Senaki\\, morning traffic", "0,DataSource=WaveCtrl tools/make_samples.py", "0,Category=Invented sample",
        "// invented traffic over an invented terrain (samples/senaki.terrain)", "#0",
        f"40,{position(*(c * NM for c in flat(42.6, 41.0)), 0, 0)},Type=Navaid+Static+Bullseye,Color=Blue,Coalition=Allies",
    ]
    for ident, name, spot in ((0x301, "EWR Zugdidi", ZUGDIDI), (0x302, "EWR Gudauta", GUDAUTA)):
        lines.append(f"{ident:x},{position(spot[0] * NM, spot[1] * NM, height(spot[0] * NM, spot[1] * NM), 0)},Type=Ground+Static+AntiAircraft,Name=55G6 EWR,Pilot={name},Color=Blue,Coalition=Allies,Country=ge")
    landed = set()
    for t in range(0, LENGTH + 1, STEP):
        if t:
            lines.append(f"#{t}")
        if t == 42:
            lines += ["0,Event=Destroyed|302|", "-302"]
        for flight in FLIGHTS:
            ident, pilot, kind, side, *_, squawk = flight
            if ident in landed:
                continue
            east, north, altitude, heading, on_ground = state(flight, t)
            line = f"{ident:x},{position(east, north, altitude, heading, bank(flight, t))}"
            if t == 0:
                line += f",Type=Air+{'Rotorcraft' if kind in HELICOPTERS else 'FixedWing'},Name={kind},Pilot={pilot},Group={pilot[:-2]},Color={side},Coalition={'Allies' if side == 'Blue' else 'Enemies'},Country={'us' if side == 'Blue' else 'ru'}"
                line += f",Squawk={squawk}" if squawk else ""
            lines.append(line)
            if on_ground:
                landed.add(ident)
                lines.append(f"0,Event=Landed|{ident:x}|{pilot} has landed at Kobuleti")
    open("samples/senaki.acmi", "w", encoding="utf-8", newline="\n").write("\ufeff" + "\n".join(lines) + "\n")


def write_sight():
    """What terrain and the curve of the Earth alone hide, once a minute: the reference for crates/radar."""
    radars = {"Senaki": site(*SENAKI, 25), "Kobuleti": site(*KOBULETI, 25), "EWR Zugdidi": site(*ZUGDIDI, 45)}
    rows = ["seconds,aircraft,radar,east_m,north_m,altitude_m,lowest_visible_m,distance_m,in_sight"]
    for t in range(0, LENGTH + 1, 60):
        for flight in FLIGHTS:
            east, north, altitude, _, on_ground = state(flight, t)
            if on_ground:
                continue
            for name, radar in radars.items():
                lowest, distance = lowest_visible(radar, east, north)
                rows.append(f"{t},{flight[1]},{name},{east:.1f},{north:.1f},{altitude:.1f},{lowest:.1f},{distance:.0f},{int(altitude > lowest)}")
    open("samples/senaki.sight.csv", "w", encoding="utf-8", newline="\n").write("\n".join(rows) + "\n")


write_recording()
write_sight()
