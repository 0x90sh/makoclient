# Roadmap

Code and marketing run **in parallel**. Fast pace: AI writes most of the code.

## What AI does not speed up

AI writes code fast. These things wait on the world, not on code:

- **Mojang approval:** done. The Azure app is approved (confirmed 2026-11-18).
- **Anticheat testing:** hundreds of hours with alt accounts. Cannot be shortened.
- **Differential tests:** every physics rule must match exactly. Writing is fast; tuning to exact numbers takes time.
- **Human review:** someone has to try every change.
- **Audience:** TikTok needs weeks of regular videos.

## Assumptions

- Start: 2026-11-10.
- Christmas holidays = more coding time.
- Dates are estimates. Compare them with reality every Sunday (see [10-organization.md](10-organization.md)).

## Phases

Founder decision 2026-11-18: the beta is a closed beta in early December 2026 with Minecraft 1.8.9 only. 1.21.11 starts after 1.8.9 is fully done. Older estimates in the table before the beta no longer apply.

Since 2026-11-29 Mako Client is free and open source (GPL-3.0, `makoclient/makoclient`): the 1.8.9 beta is public and free, the waitlist is closed, and the paid early access and Stripe sales in phase 6 are dropped. Cosmetics come from claim codes (bug reports), Mako Coins and things players do, for example inviting friends. The Contributor cape is given by hand to people who contribute. Since 2026-12-02 nothing is sold.

| Phase | When (estimate) | Product | Marketing | Done when |
| --- | --- | --- | --- | --- |
| 0 | by 2026-11-23 | Repo and CI, domain, website with waitlist, Azure app + Mojang request | TikTok, Discord, first videos | Request sent, website live, first video out |
| 1 | by 2026-12-13 | Window, wgpu renderer, 1.8.9 assets from the player's install. **Windows and Linux** (x64, plus ARM64 packages built on an ARM machine). | Devlog "first world" | We see a 1.8.9 world on Windows and Linux x64 |
| 2 | by 2027-01-03 | 1.8.9 protocol, offline server, chunks and entities | Video "first connection" | We walk around a server |
| 3 | by 2027-01-31 | 1.8.9 physics and combat, differential tests, Grim test server | Video "first PvP" | Differential tests pass, Grim does not flag us |
| 4 | by 2027-02-14 | UI, HUD, PvP modules, benchmark | FPS and input-lag comparison | Playable PvP, measured advantage |
| **A** | **2027-02-14** | | | Prototype compared with another client + player interviews. Is there a reason to switch? |
| 5 | by 2027-03-07 | Microsoft login, online servers, signed builds and updates, backend basics | Growing waitlist | No bans on Hypixel (tests keep running) |
| 5b | after 1.8.9 is done | **1.21.11 adapter**: configuration state, registries, paletted chunks, JSON block models, 1.21.11 physics (consider Azalea, MIT, as a base) | Video "two versions, one client" | 1.21.11 joins, renders and passes Grim |
| 6 | **early December 2026** | **Closed beta**, Minecraft 1.8.9 only, 50–100 testers, Stripe | Invites in waves, discount codes | Beta live, first sales |
| **B** | **end of April 2027** | | | How many testers still play after a month? Does anyone buy? |
| 7 | **May 2027** | Friends, parties, cosmetics, mod store (WASM) | Public beta in waves, before summer | Public beta |
| 8 | summer 2027 | 1.21.11 polish | Benchmark video for 1.21.11 | 1.21.11 ban-free on big servers, benchmark published |
| 9 | later | 26.x adapter, first macOS release | Benchmark video for 26.x | 26.x ban-free, benchmark published |

1.8.9, 1.21.11 and 26.x are all targets. A new version starts only when the previous one is ban-free and its benchmark is published. If players do not come back to a well-working 1.8.9, more versions will not fix it: fix 1.8.9 first.

## Decision points

**A (2027-02-14):**
- Is the client measurably faster or smoother than Lunar and Dawn?
- Do players in interviews want to switch? Why?
- How many people are on the waitlist?
- Outcome: continue / change direction / stop.

**B (end of April 2027):**
- How many of the 50–100 testers still play after a month?
- How many bought early access? From which channel?
- Outcome: public beta / start 1.21.11 / improve 1.8.9 first / stop.

## Phase 0 checklist

- [x] Private GitHub repo `mako-client`
- [x] Project rules (`CONTRIBUTING.md`), commit hook
- [x] CI (Linux build, tests, clippy; Windows cross-check on every PR; hosted Windows tests after every merge to `main` and on demand)
- [x] Website: pixel-art background, logo, banners (`brand/`, `web/`)
- [x] Website: waitlist on Discord (ran until 2026-11-29; closed now that the client is free)
- [x] Buy the domain (`makoclient.com`)
- [ ] `@makoclient` on TikTok, YouTube and X
- [x] Discord server
- [ ] "Mako" trademark check on TMview
- [x] Azure app registration (founder's Microsoft account)
- [x] Minecraft API access request to Mojang (approved 2026-11-18)
- [ ] First TikTok video
