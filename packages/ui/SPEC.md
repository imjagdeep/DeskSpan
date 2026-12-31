# DeskSpan's pieces

Colours, corners and shadows come from `theme.css`, the same file as in every DeskLab app. `npm run tokens` makes `tokens.json`, `Theme.swift` and `Tokens.kt` from it. Never type a colour in an app; the only exceptions are white on black over a live picture.

| Piece | Look | Rules |
|---|---|---|
| Page | `bg` | Desktop: dark sidebar, title 22 px heavy. Phones: one column, at most 620 wide |
| Card | `group`, `radius-card` | No border on the grey page; hairline `sep` between rows inside |
| Device row | dot, name, state, tag, latency, actions | Click selects it for the inspector. `Mirror` or `Extend` is filled while it is on |
| Transport tag | mono, 6 px corners | `USB-TUNNEL` lime. `WIFI-5GHZ`, `WIFI-6GHZ`, `LAN` outlined. `WIFI-2.4GHZ` orange: it is the likely cause of stutter |
| Status dot | `green` live, `orange` waiting, `text-3` off | Never colour alone: the state is always written next to it |
| Figures | monospace | Units always shown; `—` when unknown, never 0 |
| Latency | `green` up to 20 ms, plain up to 50, `orange` above | Round trip, not a promise of what you see |
| Cable warning | `orange-soft` with what to do | Says what was seen, then one step. No warning without advice |
| Log | mono on `well` | Newest first |
| Button | capsule; `accent` filled for the one main action | 44 pt (iOS) and 48 dp (Android) at least |
| Controls over a picture | black glass at the top, 4 seconds | Three fingers or the mouse at the top edge bring them back |

Shortcuts (desktop): Ctrl/⌘ + Shift + M mirror, E extend, D disconnect the selected device.
