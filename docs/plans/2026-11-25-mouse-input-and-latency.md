# Mouse look once per frame and lower frame latency

## Findings

- Raw motion arrived in `device_event` and turned the player on every event. Vanilla 1.8.9 (LWJGL2) sums the integer mouse counts between frames and applies sensitivity, invert and the `0.15` factor once per frame. Per-event float rounding differs from that, which an anticheat could see. At 8000 Hz it also cost CPU.
- `mark_input` pushed an `Instant` for every motion event.
- The surface config never set `desired_maximum_frame_latency`, so wgpu used 2. `QUEUED_FRAMES` and `MAX_FRAMES_IN_FLIGHT` were fixed at 3.

## Done in this change

- A motion event only adds to `cinematic_mouse` (`App::mouse_motion`). `App::cinematic_frame` applies the sum once per render frame through `CinematicCamera::frame` and `Player::turn_scaled`, the same path smooth camera already used. Freelook still turns per event because it is not vanilla behaviour. Clicks are unchanged.
- `Renderer::mark_input` and `mark_input_now` keep only the first stamp since the last present. A motion event does no `Instant::now()` once a stamp is pending.
- New video setting "Low Latency Mode" (`makoLowLatency` in `options.txt`, on by default). On: `QUEUED_FRAMES` 1, `MAX_FRAMES_IN_FLIGHT` 1, `desired_maximum_frame_latency` 1. Off: 3, 3, 2 (the old values). The values are runtime config (`Renderer::set_low_latency`); the render worker reads an `AtomicBool`.
- Difftest: `per_frame_mouse_turn_matches_java_for_summed_counts` in `crates/mako-difftest/tests/java_math.rs` with the `mouse` mode of `MathOracle.java`. 6776 cases of sensitivity, invert, summed counts and start angles, compared bit for bit with Java float/double math. Counts are fed as two partial sums to prove the accumulation.

## Must happen before the Dev build

Run `mako-bench` before and after, with Low Latency Mode on and off: FPS, frame-time p99 and input-to-present latency. Frame latency 1 with VSync on can lower throughput on some drivers. This change was not built or benchmarked locally; CI with difftest is the check.

## Mice of 1000 to 8000 Hz on Windows (2026-12-27, not measured yet)

- winit 0.30.13 handles every report on its own: `PeekMessageW`, a dispatch, `RedrawWindow` and `WM_PAINT` for its message window, `GetRawInputData`, `DefWindowProcW` and up to three events. `GameLoop` in `mako-client-base` (`platform_input/windows.rs`) sets a message hook that reads all waiting reports with `GetRawInputBuffer` and gives the game one `MouseMotion` with their sum before each frame, click and key. The Windows calls are in `mako-sysmem` (`raw_mouse/windows.rs`), because `mako-client-base` forbids `unsafe`.
- While a click or a key waits in the queue, the reports are read one at a time, so movement from after it does not count before it.
- While the game waits for its next frame, the hook sleeps too (at most 4 ms at a time) instead of waking for every report.
- Reports with a position instead of a movement (tablets, remote desktop, virtual machines) count as the pixels between two positions. winit passes the position on as if it were a movement.
- `MAKO_RAW_BATCH=0` turns all of this off.
- Linux needs no batching. Wayland and Xlib read many events from the socket at once, and winit and the game then only make a few calls without a syscall per report. What is left is that each report can wake the loop while a frame limit makes it wait, and winit has no hook to change that there.

## Remaining ideas

- Try `QUEUED_FRAMES` 2 as a middle value if 1 costs FPS.
- Apply mouse look closer to the present (late latch) after the tick, using the newest accumulator value.

## Benchmark: low latency mode (2026-11-25)

Windows 11, AMD Radeon RX 6650 XT, DX12, `mako-bench --size 1280x720 --frames 20000`, hills scene, radius 12, vsync off. Four alternating pairs with the same binary, `--low-latency` off and on.

| low latency | avg FPS (drawn) | presented FPS | 1 % low | 0.1 % low | p99 frame ms |
|---|---|---|---|---|---|
| off (3 queued, 3 in flight) | 4215 | 813 | 830 | 683 | 1.11-1.14 |
| on (1 queued, 1 in flight) | 3768 | 866 | 1006 | 547 | 0.49-0.88 |

Reading it: frames that reach the screen go up 6.5 % and the p99 frame time drops by 25-55 %, so the picture is newer when it is shown. Drawn FPS drops 11 % because fewer frames are encoded ahead and thrown away; those frames were never shown. The 0.1 % low is worse and varies a lot between runs (373-900), so it needs a longer run on Linux and on a weak iGPU before we tune further. Low latency mode stays on by default; players can turn it off in Video Settings.
