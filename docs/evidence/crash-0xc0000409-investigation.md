# CUBES crash `0xc0000409` — read-only forensic investigation

Date of investigation: 2026-12-16 (queries run ~03:08 +0600)
Scope honoured: **no editor/runtime/GPU launch, no debugger run, no source edits.**
The only file created by this investigation is this report. No commit/push.
A separate worker was concurrently modifying `apps/vela-editor/src/app.rs`
(and other files) when `git status` was checked; those changes were not touched.

## Headline conclusion

The `0xc0000409` crashes are, with high confidence (~95%) on the *mechanism*,
**Rust panics terminated by `panic = "abort"`**, not GS stack-cookie failures:

- Every vela crash carries exception sub-code **7** (`ExceptionInformation[0]=7`, WER `P9=7`).
  Per the installed SDK header
  `C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\um\winnt.h:23848`,
  `7 = FAST_FAIL_FATAL_APP_EXIT`. The GS stack-cookie code is `2`
  (`FAST_FAIL_STACK_COOKIE_CHECK_FAILURE`, line 23843) and never appears.
- The workspace release profile has had `panic = "abort"` since the initial commit
  `5529dbf` (2026-11-25) — verified at `HEAD`, `ea171c2`, `c11bf21`, `6f1c7a2`, `5529dbf`:
  `Cargo.toml:64-69` (`panic = "abort"`, `strip = "symbols"`).
- In the one crashing binary still on disk (Dec 1 runtime,
  `%LOCALAPPDATA%\Temp\opencode\target-base\release\vela-runtime.exe`,
  PE timestamp `0x6b0dd8e1` = the Dec 1 crash build), the fault RVA `0x384255`
  is byte-for-byte the `__fastfail` stub
  `b9 07 00 00 00 cd 29 0f 0b` (`mov ecx,7; int 29h; ud2`) — i.e. a deliberate
  fatal-exit call, reached via CRT `abort()`, not a cookie check.
- The panic message itself was written to stderr and lost: the editor is a
  `windows_subsystem = "windows"` GUI binary in release
  (`apps/vela-editor/src/main.rs:1-4`), logging is `env_logger`→stderr only
  (`apps/vela-editor/src/main.rs:30`, `apps/vela-runtime/src/main.rs:3113`),
  and there is no panic hook or file log anywhere in `apps/`.

What the panic(s) were *about* is **not** proven (see Ranked hypotheses).
Any Rust `panic!`/`unwrap`/`expect`/index-out-of-bounds/allocation-failure in
release builds of this workspace presents exactly like this.

Note on naming: `0xc0000409`'s NTSTATUS name is `STATUS_STACK_BUFFER_OVERRUN`,
which is why earlier docs (`docs/KNOWN_ISSUES.md:5`, `docs/GPU_SAFETY_REPORT.md:97`)
called it a "Rust fast-fail / stack buffer overrun". The sub-code (7) is the
discriminating evidence and it says fatal-app-exit (abort), so the
stack-buffer-overrun interpretation should be retired.

---

## 1. Windows Event Viewer evidence

### Exact queries used (bounded, read-only)

```powershell
# Q1 broad (first pass, Application log, last 30 d, providers Application Error / WER / App Hang)
$start=(Get-Date).AddDays(-30)
Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=$start} -MaxEvents 5000 |
  Where-Object { $_.ProviderName -match 'Application Error|Windows Error Reporting|Application Hang|\.NET Runtime' -or $_.Message -match 'vela-editor|0xc0000409' }

# Q2 narrow vela (the authoritative count below)
Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=(Get-Date '2026-11-16')} -MaxEvents 10000 |
  Where-Object { $_.Message -match 'vela-editor|vela_editor|vela-runtime' }   # -> 12 events

# Q3 control: every 0xc0000409 in window -> 33 events (incl. non-CUBES)
Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=(Get-Date '2026-11-16')} -MaxEvents 10000 |
  Where-Object { $_.Message -match 'c0000409' }

# Q4 targeted Nov 26-29 range (found the Nov 27 debug heap crash missed by Q2's 10k cap)
Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=(Get-Date '2026-11-26'); EndTime=(Get-Date '2026-11-29')} -MaxEvents 3000 |
  Where-Object { $_.Message -match 'vela|CUBES' }

# Q5 Dec 1-6 / Dec 14-15 display/GPU correlation (Application + System logs)
#    Message -match '141|nvlddmkm|LiveKernel|Tdr|vela'; System ProviderName -match 'Display|nvlddmkm|dxgkrnl'
```

### vela-named Application Error 1000 / WER 1001 pairs (all `BEX64`, `c0000409`, `P9=7`, faulting module = own exe)

| Time (local) | App | Fault offset | Lifetime* | Notes |
|---|---|---|---|---|
| 2026-11-30 01:07:45 | vela-runtime.exe `0x6b0c77e9` | `0x384255` | 22.4 s | path `target\release\vela-runtime.exe` |
| 2026-12-01 15:31:05 | vela-runtime.exe `0x6b0dd8e1` | `0x384255` | 28.4 s | path `%LOCALAPPDATA%\Temp\opencode\target-base\release\...` (binary still on disk) |
| 2026-12-02 01:41:50 | vela-runtime.exe `0x6b0f2276` | `0x384605` | 6.0 s | stub RVA shifted +0x3b0 after rebuild |
| 2026-12-02 02:18:10 | vela-runtime.exe `0x6b0f2b80` | `0x384605` | 0.8 s | dump retained (see §2); cmdline `--benchmark --benchmark-frames 60 --screenshot …pond-debug.png` |
| 2026-12-02 12:53:13 | vela-editor.exe `0x6b0fbd4b` | `0x5a5985` | 12m 35s | dump retained; cmdline `--project "…\projects\Nature Forest"`; RADAR_PRE_LEAK at 12:44:06 same process; `0x141` LiveKernelEvent at 12:53:34 (+21 s) |

\* Lifetime = crash time − process start (`Faulting application start time` FILETIME,
converted UTC→UTC+6 to match local event times / git `+0600` offsets). The ~6 h
consistency across all rows confirms the timezone handling.

Plus two non-crash WER 1001 `RADAR_PRE_LEAK_64` events (leak suspicion, process alive):
`vela-runtime.exe` 2026-11-29 22:13:22, `vela-editor.exe` 2026-12-02 12:44:06.

### `CUBES Editor.exe` (installed copy, `%LOCALAPPDATA%\Programs\CUBES\`) — 21 events

Nov 30 only: **5× `0xc0000409` crashes, all fault offset `0x596a55`**, PE timestamps
incrementing each time (`6b0d7b3c` 19:34:22; `6b0daafe` 22:58:36; `6b0dabfa` 23:01:49;
`6b0dad21` 23:06:44; `6b0dae27` 23:11:05) — i.e. rebuild/relaunch loop, deterministic
same-site abort. Lifetimes: 31.7 s, then **0.72–0.98 s** for the four evening crashes.
Also 5× Application Hang 1002/AppHangB1 that day (16:42, 16:43, 16:47, 22:49, 22:51)
and 1× RADAR_PRE_LEAK (16:38).

> Documentation correction: `docs/KNOWN_ISSUES.md:3-8` and `docs/competition/PLAN.md:170`
> say "5 editor crashes on 2026-12-02". Event Viewer shows **one** `vela-editor.exe`
> crash on Dec 2; the five are `CUBES Editor.exe` on **Nov 30**. `docs/GPU_SAFETY_REPORT.md:98-99`
> already attributes the five correctly to 2026-11-30.

### Other `0xc0000409` (control group, 33 events total in 30 d)

- `history_memory.exe` (CUBES example, see §3): 4 crash pairs 2026-12-03 23:03:35–23:04:42,
  offset `0x525e5`, sub-code 7.
- `Explorer.EXE` 2026-11-28 (fault in `ntdll.dll`), `RobloxStudioInstaller.exe` 2026-12-09
  (sub-code 7): unrelated third-party, but confirms code 7 = generic abort path on this machine.

### Separate earlier incident (do not conflate)

2026-11-27 20:30:21 `vela-editor.exe` **debug** build (`target\debug\...`),
`0xc0000374` `STATUS_HEAP_CORRUPTION`, faulting module `ntdll.dll+0x118095`,
WER `APPCRASH`/`StackHash_b8fa`. Different code, different build. No dump retained.

### After 2026-12-02 12:53:13

**Zero** further vela/CUBES-Editor crash events through 2026-12-16 in the Application log.
In particular the reported Dec 4–5 "~25 s silent self-exit" (`docs/KNOWN_ISSUES.md:7-8`)
left **no** Application Error 1000 and **no** WER 1001 — unlike every abort above.
That is evidence it was a clean exit path (e.g. editor `run()` error → `process::exit(1)`+
MessageBox, `apps/vela-editor/src/main.rs:20-27`; normal window close; runtime-style
`process::exit(0)` exists at `apps/vela-runtime/src/main.rs:974` in the Dec 2 tree),
not the `0xc0000409` mechanism. Which exact path: unknown (no stdout/stderr was captured).

### GPU/display correlation evidence (Q5)

- 2026-12-02 12:53 cluster: editor abort 12:53:13 → LiveKernel `0x1B8` 12:53:19,
  `0x141 Tdr:6_IMAGE_nvlddmkm.sys_Ampere` 12:53:34, `0x1B8` 12:53:49; further
  `0x1A8/0x1B8` clusters 13:15, 13:38, 14:19 (editor open), 14:41.
- Same event families occur **without** CUBES: 2026-10-21 `0x193`, 10-28 `0x124`,
  10-29 `0x141` (pre-project, per `docs/GPU_SAFETY_REPORT.md:76-78,87-94`);
  2026-12-14 bugchecks `0x116` (`nvlddmkm.sys`, WER-SystemErrorReporting 1019 at 17:08)
  and `0x141/0x117/0x1B8` clusters; 2026-12-15 LiveKernel `0x117` at 16:03–16:04 and
  22:07–22:09 — the same day `nvidia-smi` reported the GPU lost
  (`docs/reports/gpu-lost-2026-12-15.txt`, detected after a CPU-only build,
  no GPU workload running). No vela crash events on Dec 14–15.
- System log: no Display 4101 in windows checked; only 4107 `SDC_FORCE_MODE_ENUMERATION`
  (matches prior report). No WHEA events found.

Conclusion on correlation: the display/driver path on this machine is unstable
independent of CUBES. The Dec 2 12:53 adjacency makes a GPU-error→panic direction
plausible for that one crash, and process-death-mid-surface → display-state-check
complaints plausible in the other direction. Direction is **not** established.

---

## 2. Crash dumps

Searched: `%LOCALAPPDATA%\CrashDumps` (exists, 10 files total),
`%LOCALAPPDATA%\Microsoft\Windows\WER\ReportArchive|ReportQueue` (**do not exist**),
`C:\ProgramData\Microsoft\Windows\WER\ReportArchive` (3 folders, all Dec 15
Kernel/Edge — the `AppCrash_vela-editor...` archive named in the Dec 2 WER event
no longer exists), `…\ReportQueue` (1 empty file).

**Found and retained (still on disk):**

| File | Size | Written | Dump content (python-stdlib MDMP parse, no debugger) |
|---|---|---|---|
| `CrashDumps\vela-editor.exe.18236.dmp` | 40,601,497 B | 2026-12-02 12:53:19 | 15 streams, 92 modules, 25 threads. Exception: `0xc0000409`, info[0]=7, RIP=`vela-editor.exe+0x5a5985` (matches event). Cmdline string in dump: `"…\vela-editor.exe" --project "C:\Users\damie\CUBES\projects\Nature Forest"`. Modules incl. `vulkan-1.dll`, `nvoglv64.dll`, `RTSSVkLayer64.dll` (RivaTuner overlay), `nvgpucomp64.dll`. Fault thread = first/main thread, stack used 34,904 B. |
| `CrashDumps\vela-runtime.exe.8644.dmp` | 40,782,848 B | 2026-12-02 02:18:14 | 87 modules, 31 threads. RIP=`vela-runtime.exe+0x384605`. Cmdline: `…\vela-runtime.exe …\Temp\opencode\forest-pond-check --benchmark --benchmark-frames 60 --screenshot …\pond-debug.png`. Fault thread stack used 71,880 B. |
| `CrashDumps\history_memory.exe.{13984,35268,39128,6692}.dmp` | ~215–220 KB each | 2026-12-03 23:03–23:04 | 6 modules (ntdll/kernel32/KERNELBASE/ucrt/WS2… **no Vulkan/GPU modules**), 4 threads, RIP=`history_memory.exe+0x525e5`, info[0]=7, stack used 4,088 B. |
| `CrashDumps\rustc.exe.9224.dmp` | 2,717,031 B | 2026-12-02 11:22:55 | Compiler crash same day (not analysed; own exe). |
| ffmpeg ×2, RobloxStudioInstaller ×1 | — | Dec 9 etc. | Unrelated. |

**Not found:** dumps for the other 4 vela-runtime crashes, the 5 Nov 30
`CUBES Editor.exe` crashes, and the Nov 27 debug crash — pruned/overwritten.
`CrashDumps` retains only the latest dump per exe name. WER Temp `.mdmp` paths
in the events are long gone.

**Debugger check (existence only, by instruction nothing was run):**
`cdb`, `windbg`, `dumpchk`, `procdump` — **all NOT FOUND** on PATH.

**String triage of dumps (python stdlib regex, ascii + UTF-16LE):**
zero `.rs:<line>` / `panicked at` / `stack overflow` strings in all three dumps
checked (minidump memory does not include module `.rdata`; the formatted panic
message was on stderr, not in captured heap). Fault-thread stack scans (RSP-relative
qwords pointing into the main module) yield plausible return-address chains but,
with `strip = "symbols"` and no PDB for the crashing builds, they cannot be
mapped to source functions. Two near-miss binaries exist and were *not* mapped,
deliberately: installed `CUBES Editor.exe` (PE ts `0x6b0dc837` ≠ Nov 30 crash ts)
and rebuilt `history_memory.exe` (2026-12-03 23:06, after its 23:03 crashes).

**Preservation warning:** the two Dec 2 dumps above are the only surviving
40 MB crash dumps. Copy them (with the Dec 1 `target-base` runtime exe) before
any cleanup/pruning.

---

## 3. App-side logs

- Repo-wide grep for `0xc0000409`/`fast-fail` in `docs/` → 28 hits, all derivative
  of `docs/GPU_SAFETY_REPORT.md` + `docs/reports/gpu-incident-evidence-2026-12-02.txt`
  (which already list events §5: the same five vela crashes + Nov 27 heap crash).
  No other crash logs exist in the repo.
- `%LOCALAPPDATA%\CUBES\` contains only `editor-preferences.json` +
  `welcome-seen`. No `%APPDATA%` CUBES/vela dirs. Project `.vela/` dirs contain
  only `filesystem_cache.json`. **There is no file logging anywhere.**
- Log init trace: editor `apps/vela-editor/src/main.rs:30`
  `env_logger…default_filter_or("info")` (stderr); runtime
  `apps/vela-runtime/src/main.rs:3113` same. Editor release GUI has no console
  (`windows_subsystem`, main.rs:1-4) so stderr/env_logger output is invisible
  unless launched from a terminal with redirection — which, per KNOWN_ISSUES,
  was not done. The only user-visible error path is the startup MessageBox
  (`main.rs:45-74`, run()-Err only); panics inside the event loop never reach it.
- `history_memory` forensics: a since-deleted, never-committed example
  `crates/vela-scene/examples/history_memory.rs` (per
  `target\release\examples\history_memory.d` dep-file). Its rdata strings:
  `projects/Nature Forest/scenes/main.velascene`,
  `the forest scene could not be loaded`, `the history holds `.
  I.e. a diagnostic probe (built/crashed/rebuilt 2026-12-03 23:03–23:06 by the
  prior session) that loaded the forest scene with **vela-scene only — no GPU**.
  It crashed 4× with the identical abort, then was rebuilt; source deleted after.
  Its PDB (23:06 build) names `vela_scene::scene::Scene::entity_mut`,
  `SCENE_COUNTER`, `Arc<EntityRecord>::drop_slow` — suggestive of the
  editor-history/Arc copy-on-write path, but not proof.

---

## 4. Code-risk audit (read-only, HEAD + Dec 2-era revisions)

Era commits: `e17080c` 11-29 22:56, `0520408` 11-30 20:00, `3c275a5` 12-01 15:50,
`c66de53` 12-01 23:58, `ee12f71` 12-02 01:31, `11a61a7` 12-02 11:51 (HEAD at the
editor crash), `ea171c2` 12-02 22:58 (device-lost hardening, **after** the crash),
`6f1c7a2` 12-03 01:58 (scripting sandbox; "stop walking the scene every frame").

1. **`unsafe`**: exactly one site in the whole workspace, at HEAD and at
   `e17080c`/`0520408`/`ea171c2^` alike — editor `MessageBoxW` FFI
   (`apps/vela-editor/src/main.rs:56,73` HEAD; `:54,71` at `ea171c2^`).
   Arguments are owned, NUL-terminated UTF-16 `Vec<u16>`s; only reached on the
   startup-error path. **Not a credible corruption source for these crashes.**
   Zero `unsafe` in `crates/` (HEAD).
2. **Recursion / hierarchy walks**: `Scene::world_transform` recurses on parent
   (`crates/vela-scene/src/scene.rs:544` HEAD; `:391` at `11a61a7`) with no
   depth/cycle guard; `delete_entity` recurses over children (`:362` / `:236`);
   `is_descendant` loops unbounded (`:521-530` / `:368`); `Scene::load`
   (`:565` / `:412`) deserialises parents with **no cycle validation** (the
   step-bounded guard exists only in `can_reparent_many`, `:509-513`).
   **But ruled out for the saved forest scene**: parsing the git blobs of
   `projects/Nature Forest/scenes/main.velascene` at `0520408` (114,579 entities),
   `c66de53`/`ee12f71`/`11a61a7` (113,703 entities, 127.9 MB) shows **every
   entity's parent is null — flat scene, max depth 1, zero cycles, zero missing
   parents**. Fault-thread stacks were also shallow (34–72 KB used). Keep as a
   latent bug (cyclic *loaded* data would hang/overflow; runtime reparenting is
   guarded by `can_set_parent`), not as the Dec cause.
3. **Large stack arrays/structs**: grep for `[0; N≥1000]`-style stack buffers in
   `crates/` → none. Nothing by-value huge was found; 114k-entity load pressure
   is heap-side (serde_json 128 MB → HashMap of Arc records), not stack.
4. **Integer casts in sizing**: renderer casts are bounded/small-count
   (e.g. `crates/vela-renderer/src/gltf.rs:224` vertex count `as u32`,
   `backend.rs:218` adapter count). No evidence of a cast overflow at Dec-era
   forest sizes (104,553 grass cards, 9,986 trees per
   `forest-pond-check/import_report.json`); listed for completeness, low rank.
5. **FFI boundaries**: wgpu/Vulkan (via `ash`) and egui/winit are the live
   boundaries for editor/runtime; mlua/Lua was **not** exercised by the editor
   outside Play mode then (`docs/KNOWN_ISSUES.md:30-31`; editor Play Lua landed
   `b626e92` 12-15, scripting sandbox `6f1c7a2` 12-03) and `history_memory` had
   no Lua/GPU at all — yet crashed identically. Lua is therefore low-rank for
   the Dec 2 editor crash. Panic sites in runtime Dec 2 tree:
   `apps/vela-runtime/src/main.rs:763,856` `.expect("HDR target")` (guarded by
   `is_none_or` recreate at :752-762 — unlikely), `renderer.rs:1609`
   `.expect("key came from grouped")` (internally consistent). The far larger
   panic surface is *inside dependencies* (`wgpu` uncaptured-error default
   panic, `winit`, `egui-wgpu`) and CUBES `unwrap`s reached with
   device/validation errors — pre-`ea171c2` there was **no**
   `on_uncaptured_error` handler (added `backend.rs` in `ea171c2`, HEAD
   `crates/vela-renderer/src/backend.rs:290-302`).
6. **Memory pressure**: 128 MB scene JSON / 114k entities on a 15.9 GB machine;
   editor also keeps undo-history scene copies (`scene.rs:70,387,584` comments,
   Arc CoW at `entity_mut:392`). RADAR_PRE_LEAK fired for both editor (12:44,
   ~3.5 min into the Dec 2 session) and runtime (Nov 29). Allocation failure in
   Rust also aborts (same fastfail 7) — cannot be separated from panic-abort
   with the surviving evidence.

---

## 5. Timeline

| When | Event |
|---|---|
| 10-21…11-29 | Display/GPU LiveKernel clusters (`0x193/0x124/0x141/0x1A8/0x1B8`) pre-date CUBES. |
| 11-25 22:30 | `5529dbf` initial commit already has `panic="abort"`, `strip="symbols"`. |
| 11-27 20:30 | Debug editor heap-corruption crash `0xc0000374` (separate). |
| 11-29 | Forest reconstruction commits (`63f0429`…`e17080c`); runtime RADAR_PRE_LEAK 22:13. |
| 11-30 01:07 | vela-runtime abort (22 s lifetime). 16:38–16:47 CUBES Editor RADAR + 3 hangs. 19:34 abort (32 s). |
| 11-30 22:58–23:11 | **5× CUBES Editor aborts <1 s each**, same offset, rebuild loop. |
| 12-01 15:31 / 23:58 | Runtime abort (28 s, `target-base` build); pond commit `c66de53`. |
| 12-02 01:41, 02:18 | Runtime aborts (6 s, 0.8 s) — `--benchmark` pond check, dump retained for 02:18. |
| 12-02 11:51 | `11a61a7` committed (HEAD at editor crash). `rustc.exe` dump 11:22. |
| 12-02 12:40:37 | Editor starts `--project "Nature Forest"`. 12:44 RADAR_PRE_LEAK. |
| 12-02 12:53:13 | **Editor abort** (12m35s lifetime); `0x141` TDR +21 s; display clusters 13:15/13:38/14:19/14:41. |
| 12-02 22:58 | `ea171c2` device-lost hardening + IBL (after the crash). |
| 12-03 01:58 | `6f1c7a2` scripting sandbox, stop per-frame scene walk. |
| 12-03 23:03–23:06 | `history_memory` (scene-only probe): 4 aborts, rebuilt, source later deleted. |
| 12-04–05 | Reported ~25 s silent editor self-exit — **no WER event** (clean-exit signature). |
| 12-09 | RobloxStudioInstaller `0xc0000409/7` (unrelated control). |
| 12-14–15 | `0x116` bugchecks, LiveKernel `0x117/0x141/0x1B8`; 12-15 `nvidia-smi` GPU-lost after CPU build. No vela crash events. |
| 12-16 | This investigation. No vela aborts recorded since 12-02 (editor usage since then was limited; current `--project` hang is the other worker's separate live diagnosis — **not** this crash: it produces no 1000/1001 event so far). |

## Ranked hypotheses

1. **Mechanism (confidence ~95%, essentially proven): release `panic="abort"` → CRT `abort()` → `__fastfail(7)` `FAST_FAIL_FATAL_APP_EXIT`.** Evidence: sub-code 7 in every event/dump; `mov ecx,7; int 29h` at the exact fault RVA in the surviving Dec 1 binary; `Cargo.toml:68` panic=abort since `5529dbf`; silent stderr (GUI subsystem + stderr-only logging, no panic hook). This fully replaces the "stack buffer overrun / GS cookie" reading.
2. **Trigger — panic on the startup/first-frames path with the 114k-entity Nature Forest project (confidence ~55% that this family covers most Nov 30–Dec 2 crashes).** 9 of 10 crashes lived 0.7–32 s. Sub-candidates, indistinguishable with surviving evidence: (a) wgpu uncaptured-error default panic on a validation/device error (no handler until `ea171c2`; `GPU_SAFETY_REPORT.md:234-236` documents IBL uniform-buffer validation errors found Dec 2–3; Dec 2 editor crash precedes a `0x141` TDR by 21 s); (b) a CUBES unwrap/index panic in scene/asset/renderer load (114k entities, terrain.glb 14.7 MB, 104,553 grass cards); (c) allocation failure under memory pressure (RADAR_PRE_LEAK ×2; same abort signature).
3. **Trigger — Dec 2 12:53 editor specifically: GPU hang → device error → panic (confidence ~30%).** It is the only long-lived crash (12m35s) and the only one tightly coupled to a `0x141`. The reverse direction (process death mid-surface → display checker events) is equally consistent with the timestamps.
4. **Trigger — `history_memory` Dec 3: panic in vela-scene load/history path (confidence ~40% for that incident only).** Scene-only process (no GPU modules), strings show an `expect`-style load (`the forest scene could not be loaded`) and a history probe; PDB symbols point at `Scene::entity_mut`/Arc records. Source deleted uncommitted; crashing-build PDB absent. Unresolvable further from here.
5. **Unbounded scene-graph recursion / parent cycle (confidence <10% for Dec; ruled out for the saved scene).** Code hazard is real (`world_transform` scene.rs:544, `delete_entity` :362, `is_descendant` :521, unvalidated `load` :565 — all present Dec 2 as :391/:236/:368/:412) but the Dec 2 scene is flat (all parents null, depth 1, verified by parsing git blobs) and fault stacks were shallow. Fix anyway as a latent bug.
6. **Heap corruption via FFI/`unsafe` (confidence <10% for the `0xc0000409` series; separate Nov 27 debug crash unexplained).** The only workspace `unsafe` is the benign MessageBoxW wrapper; editor ran no Lua then. The Nov 27 `0xc0000374` debug heap crash has no retained dump and may be a distinct dependency/driver issue.
7. **Dec 15 GPU device-lost as continuation of the same root cause (confidence low, ~15%).** Device-lost was detected with no GPU workload running, amid an ongoing independent display-instability pattern (Dec 14 `0x116` bugchecks, `0x117` TDRs) that predates CUBES. Treat as machine/display-path instability that CUBES may aggravate (heavy Vulkan surface on 180 Hz DisplayPort + RTSS overlay layer present in dumps), not as proven CUBES-caused.

## Safe reproduction procedure (described only — NOT executed)

Do not run against the live GPU/editor-hang diagnosis. When the machine is free
(user not gaming, single GPU workload, announced per `docs/NEXT_SESSION.md` rules):

1. Preserve evidence first: copy the two Dec 2 dumps + `target-base` runtime exe
   + `history_memory` dumps/PDB to `docs/evidence/`-adjacent archive (outside repo
   if size is a concern) before any CrashDumps pruning.
2. Restore the Nature Forest scene from git history only if needed
   (`git show 11a61a7:projects/Nature Forest/scenes/main.velascene`, 127.9 MB) —
   the project was deleted 12-15 (`8b8dd32`); `forest-pond-check` in Temp is now
   only a husk (project.json + terrain heights).
3. Reproduce in **debug** (panic=unwind, symbols, assertions): the panic message
   + `RUST_BACKTRACE=1` backtrace print to stderr instead of aborting. For the
   runtime: `cargo run -p vela-runtime -- <project> --benchmark --benchmark-frames 60`
   with stderr redirected to a file, under a timeout. For a scene-only check,
   a `vela-scene` example equivalent to the deleted probe (load + print counts)
   in debug gives the panic location without any GPU.
4. If a release binary must be used: launch from a terminal with
   `RUST_BACKTRACE=1` and `2>editor-stderr.txt` (editor: GUI subsystem still
   inherits stderr when parented to a console), and set
   `RUST_LOG=debug`. Optionally add a panic hook logging to
   `%LOCALAPPDATA%\CUBES\editor.log` — a code change for the owner, not done here.
5. Enable WER local dumps for future occurrences (**requires user approval +
   admin; not executed**):
   `reg add "HKLM\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\vela-editor.exe" /v DumpType /t REG_DWORD /d 2` (full) plus `DumpFolder`, same for `vela-runtime.exe`. Until then rely on `%LOCALAPPDATA%\CrashDumps` (one dump per exe name — copy after each crash).

## Recommended next diagnostic steps (in order)

1. **Debug-build reproduction** (procedure above) — cheapest path to the exact
   panic file:line. Do this before any further release-build guessing.
2. **Panic hook to file** in editor+runtime main (both `main.rs` log-init sites):
   `std::panic::set_hook` writing message + backtrace to
   `%LOCALAPPDATA%\CUBES\<app>.log`, so GUI release crashes are self-describing
   even with `panic="abort"`.
3. **Preserve symbols for release builds** (separate `target/` dir with
   `strip="none"`/`debug=1`, or archive the `.pdb` per build) and copy CrashDumps
   after any crash — `strip="symbols"` + one-dump-per-name retention is why
   Nov 30–Dec 1 sites are unrecoverable now.
4. **Latent-fix (separate change, owner-assigned):** validate parent graph in
   `Scene::load` (cycle/missing/depth), make `world_transform` iterative with a
   step bound, bound `is_descendant`. Not the Dec cause, but a loaded cyclic
   scene currently hangs or overflows.
5. **Correct the record:** update `docs/KNOWN_ISSUES.md`/`PLAN.md` — five crashes
   were Nov 30 `CUBES Editor.exe`, one editor crash Dec 2; sub-code 7 =
   fatal-app-exit (panic-abort), not stack-cookie overrun.

## Explicit unknowns

- The exact panic message/location for every Dec crash (stderr never captured;
  no symbols/PDB for crashing builds; most dumps pruned).
- Whether editor/runtime/history_memory share one trigger or several
  (same mechanism, possibly different triggers — GPU validation vs scene load).
- Direction of causality in the Dec 2 12:53 crash↔`0x141` adjacency.
- What the Dec 4–5 ~25 s silent exit was (no event, no log; clean-exit family only).
- The Nov 27 debug heap-corruption cause (no dump retained).
- Whether RTSS Vulkan overlay / DisplayPort 180 Hz / driver 621.01 contributed
  (present in dumps/machine, pre-existing instability; no controlled test done).
- The deleted `history_memory.rs` source and what changed between its 23:03
  crashing build and 23:06 rebuild (uncommitted work, not in git history).

## Evidence inventory (counts)

- Event Viewer (30 d to 2026-12-16 03:08): **12** vela-named events (5 abort pairs +
  2 RADAR), **21** `CUBES Editor.exe` events (5 abort pairs, 5 hang pairs, 1 RADAR),
  **8** `history_memory` abort events, **33** total `0xc0000409` events (control),
  **2** Nov 27 debug heap-crash events, **0** vela crash events after 2026-12-02 12:53.
- Dumps found: **2** vela dumps (editor+runtime, Dec 2, ~40.6/40.8 MB),
  **4** history_memory dumps (Dec 3, ~0.2 MB), 1 rustc dump; WER archives for vela: **0** remaining.
- Debuggers present: **0 of 4** checked (cdb/windbg/dumpchk/procdump absent); none run.
- Launches during this investigation: **0**. Files created: **this report only**.

## Preservation (lead, 2026-12-16)

Both Dec 2 dumps copied out of CrashDumps (prune risk) to
`C:\Users\damie\cubes-crash-preservation-2026-12-16\` (outside repo):
- `vela-editor.exe.18236.dmp` (40,601,497 B)
  SHA256 `8B11E531D0223B18CEBC84066F5482A012C8EF8B9E55133D200413019B696285`
- `vela-runtime.exe.8644.dmp` (40,782,848 B)
  SHA256 `3482621507C0778FDEBEB77506006F01B4E18607F4AACE9E763CC056FFABD03F`

Follow-up decided: add a panic hook to editor+runtime that writes
panic message + backtrace to a persistent log file before abort —
future panics must never be silent again (see PROGRESS 2026-12-16).
