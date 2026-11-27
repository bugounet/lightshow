# Lightshow effect plugin contract

Each `.lightshow` file describes a background effect. Built-in effects use the same format as custom effects. Lightshow embeds the [built-in manifests](plugins/) in the executable so they are available on first launch.

## Installed effects

At startup, Lightshow reads custom manifests from `%LOCALAPPDATA%\Lightshow\plugins` in path order. A manifest with a new `id` adds an effect to the library. The first valid profile file with the same `id` as a built-in effect overrides the embedded definition. The library reports invalid files and duplicate IDs among profile files.

## Manifest format

A manifest is a UTF-8 file with a `.lightshow` extension and a maximum size of 16 KiB. Empty lines and lines beginning with `//` are ignored. The first nonempty, noncomment line is `lightshow-scenario 1` or `lightshow-scenario 2`. Each subsequent line contains a case-sensitive key and its value, separated by whitespace. Unknown, duplicate or incompatible fields cause the file to be rejected. Only `frame` may appear more than once.

| Common field | Value |
|---|---|
| `id` | Required stable ID of 1–64 ASCII characters. The first character is a lowercase letter. Subsequent characters may also be digits, periods, hyphens or underscores. |
| `name` | Required display name of 1–40 characters without control characters. Used in English and as the fallback in French. |
| `name-fr` | Optional French display name with the same limits as `name`. Supported in both manifest versions. |
| `renderer` | Required in v2. Version 1 uses `timeline` implicitly and accepts its original syntax. |

| Renderer | Behavior and parameters |
|---|---|
| `rotation` | Rotates colors in angular order around the room. `background palette` distributes the palette. `black` and `fixed` rotate the first color over black or the background color selected in the desk. The default is `palette`. |
| `wave` | Moves colors across the room in the selected direction. `background palette` keeps the last color. `background black` returns each light to black after the wave passes. The palette is the default background. |
| `blink` | Chooses a color and intensity per light on each beat and applies dimming from the active music source. |
| `screen` | Samples the chosen screen region and uses audio-driven brightness. The desk provides region and radius controls. Missing capture produces black. |
| `fixed-color` | Sets hue, saturation and brightness per RGB fixture. Dimmer-only fixtures use brightness. Fixtures excluded from the effect retain their color at activation. Settings are saved with the cue. |
| `blackout` | Sets the background to black. |
| `timeline` | Plays keyframes in a musical loop. |

### Keyframe loops

| Field | Value |
|---|---|
| `period` | Required loop length of 0.25–128 beats inclusive. Fractional values use a decimal point. |
| `axis` | Defaults to `global`. `x` runs left to right and `y` runs top to bottom. |
| `spread` | Signed offset between the two ends of the axis, from −128 to 128 beats. Defaults to 0. |
| `interpolation` | Defaults to `linear`, interpolating RGB to the next color and across the loop boundary. `step` holds the color. |
| `frame` | 1–64 lines of `frame <beat> <color>`. The first beat is 0. Subsequent beats increase strictly and remain below `period`. |

Each light's phase is `(musical time − position along the axis × spread) modulo period`. The position ranges from 0 to 1 on the room layout and is 0 for the global axis. Colors are fixed RGB values in `#RRGGBB` form or indices from `@0` to `@15` wrapped to the length of the active palette. The color intensity control blends palette colors from white to their reference value. The [Aurora example](examples/aurore.lightshow) is a complete v1 loop.

## Rendering and profiles

Each plugin produces one RGB triplet per light in room layout order. The desk supplies the rendering inputs, applies brightness and any available transition fade, then applies live controls. The manual spot and drops overlay any scenario. The preview and effect outputs receive the same result.

The active scenario, nine pad assignments and fades are saved by ID. Names and file order can change. Lightshow migrates old numeric effect and pad values when loading preferences. When a custom effect is missing, its pad appears empty and the last selected built-in effect serves as the fallback. Restoring the file with the same ID restores the saved references.
