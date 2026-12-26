"""Writes samples/nellis.acmi and samples/nellis.exercise.ron: a quarter of an hour over the NTTR, for a shared session (docs/TOGETHER.md).

The traffic is invented, over the real places of `crates/app/data/positions/nevada.ron`. Run it from the root: python3 tools/make_nellis.py
"""
import math

START, LENGTH, STEP = "2026-12-24T09:37:00Z", 900, 2
KT, FT = 1852 / 3600, 0.3048
LON0, LAT0 = -115, 37
NELLIS = (-115.034, 36.236)

# id, name, callsign, spoken, type, short type, how many, code, knots, then places: longitude, latitude, feet. A flight goes round its last ones for ever.
FLIGHTS = [
    (0x101, "VIPER11", "Viper 1-1", "F-16C_50", "F-16C", "F16C", 4, 5211, 420, [(-115.55, 37.24, 24000), (-115.46, 37.26, 24000), (-115.45, 37.05, 21000), (-115.53, 37.05, 24000)], 4),
    (0x102, "HOG11", "Hog 1-1", "A-10C_2", "A-10C", "A10C", 2, 5222, 250, [(-115.70, 36.69, 15000), (-115.60, 36.69, 15000), (-115.60, 36.67, 14000), (-115.72, 36.66, 15000)], 4),
    (0x103, "MAZDA31", "Mazda 3-1", "F-15ESE", "F-15E", "F15E", 2, 5233, 460, [(-115.70, 37.50, 28000), (-115.48, 37.52, 28000), (-115.47, 37.32, 26000), (-115.55, 37.32, 28000), (-115.56, 37.49, 28000)], 5),
    (0x104, "VIPER21", "Viper 2-1", "F-16C_50", "F-16C", "F16C", 4, 5214, 400, [NELLIS + (2000,), (-114.98, 36.55, 12000), (-114.96, 36.95, 20000), (-115.12, 37.32, 22000), (-115.45, 37.48, 22000), (-115.60, 37.50, 22000), (-115.45, 37.36, 22000)], 3),
    (0x105, "BOXER51", "Boxer 5-1", "C-130", "C-130", "C130", 1, 5241, 260, [(-115.20, 36.60, 14000), (-115.02, 36.42, 9000), (-114.90, 36.36, 6000), (-114.96, 36.30, 4500), NELLIS + (2100,)], 1),
    (0x106, "SHADO61", "Shadow 6-1", "UH-60A", "UH-60", "H60", 1, 5252, 120, [(-115.95, 36.62, 6500), (-115.80, 36.60, 6500), (-115.68, 36.59, 4200), (-115.80, 36.62, 6500)], 4),
    (0x107, "TREND77", "Trend 7-7", "E-3A", "E-3A", "E3A", 1, 5261, 360, [(-114.70, 37.10, 30000), (-114.50, 37.10, 30000), (-114.50, 36.70, 30000), (-114.70, 36.70, 30000)], 4),
    # one that has nobody's plan, and goes where it should not
    (0x201, "", "Mooney", "Yak-52", "", "", 0, 1200, 150, [(-116.20, 36.50, 9500), (-115.70, 36.63, 9500), (-115.30, 36.75, 9500)], 1),
]
PEOPLE = {"VIPER11": "BJ", "HOG11": "BJ", "MAZDA31": "BJ", "VIPER21": "KE", "BOXER51": "NA", "SHADO61": "CR"}
AREAS = {"VIPER11": ("R-61A", "341.925", "10:15"), "HOG11": ("R-64C", "288.800", "09:50"), "MAZDA31": ("COYOTE A", "234.325", "10:15")}


def metres(a, b):
    return math.hypot((b[0] - a[0]) * 60 * 1852 * math.cos(math.radians(LAT0)), (b[1] - a[1]) * 60 * 1852)


def heading(a, b):
    return math.degrees(math.atan2((b[0] - a[0]) * math.cos(math.radians(LAT0)), b[1] - a[1])) % 360


def fly(places, turns, knots, second):
    """Where it is after that many seconds: along its places, then round the last `turns` ones."""
    legs = [(places[i], places[i + 1]) for i in range(len(places) - 1)]
    loop = places[-turns:]
    if turns > 1:
        legs += [(loop[i - 1], loop[i]) for i in range(turns)] * 60
    left = second * knots * KT
    for a, b in legs:
        length = max(metres(a, b), 1.0)
        if left <= length:
            part = left / length
            return [a[i] + (b[i] - a[i]) * part for i in range(3)], heading(a, b)
        left -= length
    return list(places[-1]), heading(*legs[-1])


def seconds(clock):
    return int(clock[:2]) * 3600 + int(clock[3:]) * 60


out = ["\ufeffFileType=text/acmi/tacview", "FileVersion=2.2", f"0,ReferenceTime={START}", f"0,ReferenceLongitude={LON0}", f"0,ReferenceLatitude={LAT0}",
       "0,Title=Nellis\\, morning on the ranges", "0,DataSource=WaveCtrl tools/make_nellis.py", "0,Category=Invented sample", "#0"]
at = lambda lon, lat: f"{lon - LON0:.7f}|{lat - LAT0:.7f}"
out.append(f"40,T={at(-115.75, 37.05)}|0,Type=Navaid+Static+Bullseye,Color=Blue,Coalition=Allies")
out.append(f"301,T={at(-115.695, 36.319)}|2700,Type=Ground+Static+AntiAircraft,Name=FPS-117,Pilot=Angel Peak,Color=Blue,Coalition=Allies,Country=us")
out.append(f"302,T={at(-115.88, 37.35)}|1900,Type=Ground+Static+AntiAircraft,Name=FPS-117,Pilot=North Range,Color=Blue,Coalition=Allies,Country=us")
for second in range(0, LENGTH + 1, STEP):
    if second:
        out.append(f"#{second}")
    for number, callsign, spoken, kind, _, _, _, code, knots, places, turns in FLIGHTS:
        (lon, lat, feet), course = fly(places, turns, knots, second)
        line = f"{number:x},T={at(lon, lat)}|{feet * FT:.1f}|0|0|{course:.1f}"
        if second == 0:
            kinds = "Air+Rotorcraft" if kind == "UH-60A" else "Air+FixedWing"
            line += f",Type={kinds},Name={kind},Pilot={spoken},Group={spoken},Color=Blue,Coalition=Allies,Country=us,Squawk={code:04d}"
        out.append(line)
open("samples/nellis.acmi", "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")

plans, commands = [], []
for _, callsign, spoken, _, kind, short, count, code, *_ in FLIGHTS:
    if callsign:
        plans.append(f'        (callsign: "{callsign}", spoken: "{spoken}", short_type: "{short}", aircraft_type: "{kind}", aircraft_count: {count}, code: Some({code}), is_friend: true, from: "Nellis", to: "Nellis"),')
    if callsign in PEOPLE:
        commands.append(f'        (time_s: 0.0, subject: Callsign("{callsign}"), order: Hold(by: "{PEOPLE[callsign]}")),')
    if callsign in AREAS:
        area, mhz, until = AREAS[callsign]
        commands.append(f'        (time_s: 0.0, subject: Callsign("{callsign}"), order: CheckIn((aircraft_count: {count}, areas: ["{area}"], until_s: Some({seconds(until)}), frequency: "{mhz}", remarks: "", is_cleared: true, time_s: 0.0))),')
open("samples/nellis.exercise.ron", "w", newline="\n").write("\n".join([
    "// What goes with nellis.acmi: invented plans, and who has whom at first. Made by tools/make_nellis.py.", "(",
    '    title: "Nellis, morning on the ranges",', "    weather: [",
    '        (airfield: "Nellis", wind_from_deg: 40, wind_kt: 8, qnh_hpa: 1015, is_new: false, letter: "C"),', "    ],",
    "    plans: ["] + plans + ["    ],", "    commands: ["] + commands + ["    ],", ")", ""]))
