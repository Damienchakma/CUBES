# D: drive migration report

Status: **Tested** on the D: copy (build, tests, CLI); the C: copy is kept until you confirm its removal.

## What moved

- Source workspace: `C:\Users\damie\CUBES` (110.5 GB, 137,709 files).
- Destination: `D:\CUBES` (new).
- Method: `robocopy C:\Users\damie\CUBES D:\CUBES /E /XD target /R:2 /W:2 /MT:8`
  - 7,216 files, 978 MB copied, 0 failed, 14 s.
  - `target/` (109.5 GB, of which 103.75 GB is the debug build cache) was deliberately NOT copied: it is a regenerable cache, and copying it would have taken hours for no benefit. It is still intact on C:.
- Git history, branches and all uncommitted work travelled with the tree (the working tree was committed first; the only untracked entry is `projects/Dark Fantasy Village/.vela/`, an editor cache, copied as-is).

## Verification of the D: copy

```
git -C D:\CUBES log --oneline -1     a912ab8 content(jungle): extend the opaque shell below the horizon (v34)
git status                          same as C: (only the untracked cache)
SHA-256 spot-check (C: vs D:)       Cargo.toml, Cargo.lock, scene.rs, runtime main.rs,
                                   Tropical Jungle scene, PROGRESS.md - all MATCH
file count                         C: 7,216 (target excluded)   D: 7,216
cargo build --workspace --jobs 4    Finished in 2m 43s
cargo test --workspace --jobs 4     30 test binaries green
cargo fmt --check                  clean
D:\CUBES\target\debug\vela.exe      --help works; inspect-project of Tropical Jungle
                                   loads (9,087 entities, imports current)
```

## What was NOT done

- Nothing on C: was deleted. The old workspace (source plus the 109.5 GB `target/`)
  remains until you confirm; deleting it is the last, irreversible step and it
  is yours to approve.
- No GPU or display setting was read or changed; the editor and runtime were
  not launched (their verification needs GPU permission, which is suspended).
- No absolute path in scripts was rewritten yet: the tools resolve paths
  relative to their own file location or take paths as arguments, so they work
  from either root; this is re-checked when each is next used.
