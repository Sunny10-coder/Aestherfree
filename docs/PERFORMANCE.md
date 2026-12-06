# Performance

## Targets (from the specification)

| Metric | Target | Measured |
|---|---|---|
| Resident memory, active | ≤ 120 MB | **not measured** — needs the Windows build |
| Warm launcher open | < 100 ms | **not measured** |
| Idle CPU | ~0% | **not measured** |

Nothing in this document is a measurement. It records the design decisions that are
supposed to protect those numbers, so the first Windows build can be profiled against
them.

## Design decisions

- **No web engine.** No Chromium, WebView2, Node or embedded browser is linked; the
  release binary contains only Rust and Win32/D3D imports.
- **Size-tuned release profile**: `opt-level = "s"`, fat LTO, `codegen-units = 1`,
  `panic = "abort"`, stripped. Optional crates are behind feature flags rather than
  always-on dependencies.
- **Capability-gated polling.** A widget whose sensor is unavailable is never polled;
  hidden widgets are suspended (`Scheduler::set_visible`), and repeated failures back
  off exponentially to a 15-minute ceiling. There is no per-widget timer thread.
- **One render loop, vsync-paced.** `Present(1, 0)` paces frames to the display; the
  UI asks the scheduler once per tick instead of waking per widget.
- **GPU-only capture.** Desktop duplication writes into a private texture; there is no
  readback and no CPU blur.
- **Bounded work everywhere**: search history, automation history, extension output and
  file-op progress are all capped, so a long session cannot grow without limit.

## How to measure on Windows

```powershell
# Memory and CPU of the shell process
Get-Process AETHER | Select-Object WorkingSet64, PrivateMemorySize64, CPU
# Warm launcher latency: instrument around the show path, 30 runs, report p50/p95
```

Record the machine (CPU, GPU, Windows build) with any number you publish.
