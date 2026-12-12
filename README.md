# Third Person Camera

A client-side over-the-shoulder camera for [Horizon](https://github.com/horizon-rust/horizon) that moves the vanilla
third-person view to the side, and draws the eye ray and its impact point in the world, so you can see what you aim
at while the camera sits behind the shoulder.

## Features

- **Over-the-shoulder framing** — shift the camera left, right, or keep it centered.
- **Adjustable distance** — 1 to 12 blocks from the player.
- **Lateral and vertical offsets** — fine-tune the exact camera position in blocks.
- **Collision aware** — when the offset would push the camera into a block, it retries with smaller fractions of the
  offset (100% → 66% → 33% → vanilla position) instead of clipping.
- **Eye ray** — draws the aim ray from the player's eyes into the world, solid for the first half and fading out
  toward the hit. Width and opacity are configurable.
- **Impact point** — a screen-aligned cross just before where the ray hits, one pixel wider than the ray. It takes the
  nearest of the block under the crosshair, a traced entity and a 1024-block raycast, and interpolates entity motion
  between the last two ticks so it moves with the frame instead of stepping at 20 Hz.
- **Toggleable** — the mod, the ray and the impact point each have their own switch.

Only the back third-person view is touched: first person and front third person behave as vanilla.

## Settings

| Setting              | Range / options        | Default |
| -------------------- | ---------------------- | ------- |
| Over-the-shoulder camera | on / off           | on      |
| Camera distance      | 1.0 – 12.0 blocks      | 4.0     |
| Shoulder             | left / center / right  | right   |
| Lateral offset       | 0.0 – 3.0 blocks       | 0.45    |
| Vertical offset      | -0.5 – 1.5 blocks      | 0.15    |
| Eye ray              | on / off               | on      |
| Eye ray width        | 1 – 6 px               | 3       |
| Eye ray opacity      | 0.05 – 1.0             | 0.15    |
| Impact point         | on / off               | on      |
| Impact point opacity | 0.05 – 1.0             | 0.20    |

## Requirements

Client side only, no server install needed.

- Horizon native mod API `0.2`
- Game build `26.3`, pinned to `f1bb66f` / mixins `e59da90`
- Native mod: it compiles on the first launch and runs with the player's permissions (`--trust-native-code`)

## Building

```sh
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/third_person_camera.hmod
```

The package pinned by the registry is `target/horizon-mod/third_person_camera.hmod`. Its digests and the exact SDK
it was built against are in [BUILD.md](BUILD.md).

## License

MIT, see [LICENSE](LICENSE).
