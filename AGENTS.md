# liquid-taskbar: instructions for coding agents

You are continuing an unfinished project: a Rust replacement for the Windows 11 taskbar, forked
from Glassbar. **All the new work is merged on the `integrate` branch**; `main` has only part of it
(PR #1). Your job is to test `integrate` on real Windows 11, fix what fails, finish the open items,
then merge `integrate` into `main`.

## Before you change anything

1. Read [HANDOVER.md](HANDOVER.md) in full. It is in Vietnamese and is the source of truth for
   status, next steps, remaining work (section 6), known defects and the Windows checklist.
2. Read [CLAUDE.md](CLAUDE.md) for the rules inherited from Glassbar. Where it disagrees with
   HANDOVER.md, HANDOVER.md wins. QA.md and PRODUCT.md describe the original Glassbar.
3. Run `git fetch --all`, `git status` and `git log --oneline --all -20`.
4. Tell the user, in Vietnamese, where the work stands and which step you will do next.

## Start here

```powershell
git config user.email "147192155+Heizdoobert@users.noreply.github.com"
git fetch --all
git switch integrate
```

Then follow HANDOVER.md: the first run is section 5, the checks are section 8.

After every fix or wiring step:

```powershell
cargo build --locked --release
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace
```

Fix failures before the next step. Commit each step on its own, and update HANDOVER.md in the same
commit: what was checked, which items are done, and the real test output.

## Safety rules

- **Ask the user before you run the app without `--qa`, install it, uninstall it, sign out, or
  restart Explorer.** A normal run hides their taskbar and hooks their keyboard. Do it only after
  the first-run steps in HANDOVER.md section 5 and the user's yes.
- Before the first normal run, go through HANDOVER.md section 5 with the user: a virtual machine or
  spare account, and how to get the taskbar back.
- Never run `tools/harness` `fake-shell` on real Windows.
- Never set `LIQUID_TASKBAND_LIVE_TEST` on a real desktop. It lets the `taskband` roundtrip test
  take over a live taskbar; use it only on Wine or a disposable machine.
- Never hide the taskbar unless its original setting is saved and the guard is running.
- Leave `wallpaper` as the default glass mode until items C5 to C8 are fixed and checked.

## Working rules

- Nothing here has been proven on Windows 11. Report what you ran and saw. Do not describe
  something as working because it compiles or because a document says so.
- Do not copy code from GPL or AGPL projects (HANDOVER.md section 10). Record any other borrowed
  code in THIRD-PARTY-NOTICES.md in the same commit.
- Put new decisions in modules without Win32 types, with a test.
- Fix the cause, keep changes small, and add no features outside the handover without asking.
- Work on `integrate` or a branch from it. Do not push to `main`, force-push or delete an `lt/*`
  branch unless the user asks. This repository is public: no secrets, logs, personal paths or
  private email addresses in commits.
- Never open pull requests, issues or releases on the original Glassbar repository.

## When you stop

Leave the branch building, commit, and update HANDOVER.md so the next agent can continue from it.
Tell the user in Vietnamese what was done, what was tested and how, what is still open, and which
Windows checks need them.
