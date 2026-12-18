# Winch scene (Rive CLI project)

Script-free dark scene of the balcony pulley, rope, key basket and a depth ruler.

- **Artboard:** `Winch` (`360 x 600`), **state machine:** `WinchStateMachine` (a looping glow "breathe").
- **View model `Winch`:**

| Property | Type | Drives |
| :--- | :--- | :--- |
| `position` | Number `0`-`100` | `0` = basket at the balcony, `100` = on the ground: basket height, rope length, pulley turns, ruler marker. |
| `accent` | Color | Pulley rim, hub, basket outline, ruler marker and glow colour (ready / lowering / paused / raising). |
| `moving` | Number `0`/`1` | Fades the glow behind the pulley in and out. |

The words (status, depth %, labels) are HTML in `src/lib/WinchScene.svelte`: the web app uses
`@rive-app/canvas-lite` (940 KB wasm instead of 2.4 MB, so the page fits the board's OTA slot), and the lite runtime
does not draw Rive text.

```bash
rive . --verify                              # 0 errors / 0 warnings
rive . --screenshot=build/a.png --data=position=60 --data=accent=FFF59E0B   # headless render
bun run rive                                 # publish -> src/assets/keybox-winch.riv (needs `rive login`)
```
