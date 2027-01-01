# Contributing to Mako Client

Thanks for helping. Bug reports, ideas and pull requests are all welcome.

## Reporting a bug

Open an [issue](https://github.com/makoclient/makoclient/issues) with:

- what you did, what you expected and what happened;
- your OS, the Mako version (bottom left of the launcher) and the server, if any;
- the client log (Launcher → Settings → open log), with tokens and IP addresses removed.

Anticheat flags are the most useful reports: name the server and the anticheat, and what you were doing.

Security problems: use [private vulnerability reporting](https://github.com/makoclient/makoclient/security/advisories/new), not a public issue.

## Pull requests

1. Fork, make a branch, keep the change small: one pull request is one thing.
2. Read the [project rules](#project-rules) below. They apply to humans and AI agents alike. The most important ones:
   - **Vanilla behaviour.** Physics, combat and packets must match 1.8.9 bit for bit. A behaviour change needs a differential test against the real client (`crates/mako-difftest`).
   - **No Mojang code or assets.** Never copy decompiled Minecraft code or commit game files. Assets are loaded from the player's own install.
   - **No copied code with an incompatible license**, and no cheating features (reach, aim assist, autoclicker, X-ray, ESP).
3. Before you open the pull request, run for the crates you changed:

   ```
   cargo fmt --all
   cargo clippy -p <crate> --all-targets -- -D warnings
   cargo test -p <crate>
   ```

   CI runs the full workspace on every pull request. A maintainer has to approve the first CI run from a new contributor.
4. Fill in the pull request template: what changed, how you tested it, and how AI was used.

## AI tools

Using AI tools is fine. Mako itself is built with a lot of AI help. We ask three things:

- **Say so.** The pull request's "AI use" section names the tool and what it did, or says "none".
- **Review it.** You have read and understood every changed line. "The AI wrote it" is not a reason to merge.
- **Run it.** You ran the checks above yourself and report the real results, including what failed or was not run.

You may name the AI tool in a commit message's text, but do not add `Co-authored-by` or `Generated with` lines for AI tools. The pull request is where the details go.

## Project rules

Read [docs/README.md](docs/README.md) before larger work. Architecture: [docs/03-architecture.md](docs/03-architecture.md). Decisions: [docs/decisions.md](docs/decisions.md). Everything in the repository is written in English.

### Hard rules (never break)

1. **No copied code with an incompatible license.** Never copy, translate or closely paraphrase code from GPL, LGPL, AGPL, PolyForm, ARR or unlicensed projects. This includes ViaVersion, ViaFabricPlus, ViaProxy, Iris, Sodium, Horizon (LGPL since 2026-11-15), OpenJDK and Minecraft mods. Ideas and features are fine; write the code from a description.
2. **No Mojang code or assets.** Never copy or translate decompiled Minecraft code. Never commit Minecraft jars, textures, sounds, models, language files or decompiled sources. Assets are loaded at runtime from the player's own install. The website uses only our own art.
3. **MIT/Apache code** (for example Azalea) may be reused only with its license notice kept. Record it in `THIRD_PARTY_NOTICES.md`.
4. **No secrets in the repo or logs.** Never log, print, commit or send Microsoft, Xbox or Minecraft tokens. Tokens live only in the OS keychain (refresh token) or memory (access token). One exception: when the Windows Credential Manager takes no new entry, because it is full, the refresh token goes into a file that Windows encrypts for the signed-in user (`docs/05-security.md`). Our backend never receives Microsoft or Minecraft tokens.
5. **No unfair-advantage features.** No reach, aim assist, autoclicker, X-ray, ESP or anything a server would call cheating. Every feature must be disableable by servers through the server API.
6. **Dependencies must be compatible with GPL-3.0** (MIT, Apache-2.0, BSD, Zlib, ISC, Unicode, MPL-2.0). `cargo deny` enforces this.
7. **No third-party trackers** on the website or in the client. Privacy is a core promise.

### Behaving exactly like vanilla

Anticheats see packets and movement, not our language. Small differences get players banned.

- Physics and combat must match the vanilla version bit for bit.
- Use `f32`/`f64` exactly where Java does. Keep Java's operation order. Never use `mul_add` or other FMA in game logic.
- 1.8.9 uses a 65,536-entry sine table, not exact `sin`. Match it.
- Packet order and timing must match vanilla.
- Every behaviour change needs a differential test against real Java (`mako-difftest`). No test, no merge.

### Code quality

- Rust stable, edition 2024. `cargo fmt`. `cargo clippy -- -D warnings` must pass.
- No comments or docstrings unless the code is truly non-obvious.
- Follow existing code and naming in the crate you touch.
- Prefer existing open-source crates over writing our own (check the license first).
- `unsafe` only in small modules, with a one-line `// SAFETY:` reason.
- Errors: `thiserror` in libraries, `anyhow` only in binaries and tools.
- No `unwrap()`/`expect()` on data from the network or disk. Validate sizes and depths of all packet and NBT data.
- Hot paths (render, meshing, packet decode): no allocation per frame or per packet where avoidable. Check with the benchmark.
- Never weaken a test, a lint or a CI check to make it pass. Fix the cause.
- No dead code, no commented-out code, no TODOs without an issue.
- New decision: add a row to `docs/decisions.md`. Architecture change: update `docs/03-architecture.md`.
- Performance-sensitive change: run `mako-bench` and report before and after.
- Platform code must work on Windows and Linux (X11 and Wayland). Do not break macOS builds.

## License

By contributing you agree that your contribution is licensed under the [GPL-3.0](LICENSE), like the rest of Mako.
