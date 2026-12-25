# Who does what, and what waits for what
Several agents write at the same time, each in its own files; one of them (the orchestrator) alone builds, tests, looks at the window
and commits. Times are those of 25 December 2026, UTC. The critical path is in red.

```mermaid
gantt
    title Client of WaveCtrl
    dateFormat HH:mm
    axisFormat %H:%M
    section Orchestrator
    A0 workspace and window            :done, a0, 15:52, 14m
    Shared types, chart, exercise      :crit, done, types, 15:56, 5m
    Session, player, application       :crit, done, session, after types, 7m
    A7 tools, menus, command line      :done, a7, after session, 4m
    Integration, tests, pictures       :crit, done, integration, 16:20, 25m
    Second integration                 :crit, done, second, 16:55, 20m
    section Truth to picture
    A1 world, terrain, ACMI            :done, a1, after types, 8m
    A2 and A3 model, tracks, replay    :crit, done, a23, after types, 19m
    Review of the radars, rule 1       :done, r1, 16:42, 6m
    Fixes, placing charts on DCS maps  :crit, done, f1, after r1, 18m
    section Scope
    A4 renderer, font, relief, map     :crit, done, a4, after types, 15m
    A5 traffic and labels              :crit, done, a5, after types, 23m
    Saved views, layers, colours       :done, v1, 16:42, 13m
    section Window
    A6 bars, panels, floating windows  :done, a6, after session, 16m
    B4 precision approach              :done, b4, after a1, 15m
    Military overhead breaks           :done, breaks, 16:46, 20m
    B1 label editor, profiles, themes  :done, b1, 16:21, 15m
    B2 debrief                         :done, b2, 16:12, 3m
    B3 coverage                        :done, b3, 16:14, 2m
    Review of the scope and the window :done, r2, 16:42, 8m
    Fixes                              :done, f2, after r2, 16m
    Vectoring, search, alerts          :done, v2, 16:42, 15m
    Welcome, saved sessions, practice  :done, v3, 16:42, 11m
    Research, military displays        :done, mil, 16:55, 8m
    Identity symbols, air defence      :done, mil2, 17:10, 8m
    section Third wave
    User guide in two languages        :done, g1, 17:25, 6m
    Fresh review, sessions never lost  :done, r3, 17:25, 18m
    Live Tacview missions              :done, k2, 17:25, 21m
    Tracks without a plan, undo        :done, w3, 17:25, 23m
    Twelve theatres of DCS             :crit, done, t3, 17:25, 32m
```

Critical path: shared types, then the slowest of model, renderer and labels, then integration. B1 waits for the labels, B2 and B3 for the
model; B4 only needs the shared types.
