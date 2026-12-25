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
    Integration, tests, pictures       :crit, integration, 16:15, 60m
    section Truth to picture
    A1 world, terrain, ACMI            :done, a1, after types, 8m
    A2 and A3 model, tracks, replay    :crit, a23, after types, 20m
    section Scope
    A4 renderer, font, relief, map     :crit, a4, after types, 20m
    A5 traffic and labels              :crit, a5, after types, 20m
    section Window
    A6 bars, panels, floating windows  :a6, after session, 20m
    B4 precision approach              :b4, after a1, 20m
    B1 label editor, profiles, themes  :b1, after a5, 25m
    B2 debrief                         :b2, after a23, 25m
    B3 coverage                        :b3, after a23, 25m
```

Critical path: shared types, then the slowest of model, renderer and labels, then integration. B1 waits for the labels, B2 and B3 for the
model; B4 only needs the shared types.
