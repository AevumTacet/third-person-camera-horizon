# Third Person Camera

A client-side over-the-shoulder camera for [Horizon](https://github.com/) that replaces
the vanilla third-person view with a configurable offset, without leaving third person.

## Features

- **Over-the-shoulder framing** — shift the camera left, right, or keep it centered.
- **Adjustable distance** — 1 to 12 blocks from the player.
- **Lateral and vertical offsets** — fine-tune the exact camera position in blocks.
- **Collision aware** — when the offset would push the camera into a block, it falls back
  through smaller fractions of the offset instead of clipping.
- **Third-person crosshair** — projects the real aim point (entity, block, or raycast hit)
  to the screen and draws it, with configurable opacity. Interpolated per frame, so it
  tracks the camera instead of stepping at tick rate.
- **Toggleable** — the mod can be disabled entirely, restoring the vanilla camera.

## Settings

| Setting              | Range / options            | Default   |
| -------------------- | -------------------------- | --------- |
| Over-the-shoulder camera | on / off               | on        |
| Camera distance      | 1.0 – 12.0 blocks          | 4.0       |
| Shoulder             | left / center / right      | right     |
| Lateral offset       | 0.0 – 1.5 blocks           | 0.45      |
| Vertical offset      | -0.5 – 1.5 blocks          | 0.15      |
| Crosshair in third person | on / off              | on        |
| Crosshair opacity    | 0.0 – 1.0                  | 1.0       |

## Requirements

Client side only, no server install needed.

- Horizon native mod API `0.2`
- Game build `26.3`
