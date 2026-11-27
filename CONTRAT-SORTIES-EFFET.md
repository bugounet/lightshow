# Effect output interface contract v1

An effect output connects the stage to devices controlled by a plugin. Built-in plugins drive Hue lights and virtual fixtures. Each device has an identity and a position on the room layout.

## Inventory and stage

The stage stores a normalized `(x, y)` position in `[0, 1]` for each stable key `(connector ID, local device ID)`. The connector ID identifies a configured instance, so two instances can expose the same local ID.

A connector publishes complete inventory snapshots. A successful refresh replaces only its inventory. A failed read preserves the last known inventory. Publishing a device and adding it to the stage are separate operations.

## Install an instance

Place a UTF-8 `.json` manifest in `%LOCALAPPDATA%\Lightshow\plugins\effects`, then restart Lightshow. Each manifest describes one instance. The executable path can be absolute or relative to the manifest. Lightshow launches it directly and passes each element of `args` as a separate argument.

Lightshow also reads the legacy `plugins\lights` directory and accepts the historical `--light-output` flag. If both directories contain the same ID, the valid `plugins\effects` manifest takes precedence.

This example loads a second instance of the built-in simulator. Adjust the path to your executable.

```json
{
  "version": 1,
  "id": "simulation.backdrop",
  "name": "Stage backdrop simulation",
  "executable": "C:/Lightshow/lightshow.exe",
  "args": ["--effect-output", "simulation"],
  "fixtures": ["demo-0", "demo-1"]
}
```

An instance ID starts with a lowercase ASCII letter and contains at most 64 lowercase letters, digits, periods, hyphens or underscores. The reserved IDs `hue` and `simulation` identify the built-in instances.

The `args`, `fixtures`, `config` and `setup_page` fields are optional. `fixtures` lists the device IDs initially included in the room layout. Later choices from the desk take precedence per device. `config` is passed to the plugin when opening the session. An additional instance of the Hue plugin accepts an object with `ip` and `zone` for an already paired bridge. `setup_page` supplies the initial command for a plugin's configuration page.

## Effect output plugin protocol v1

The host starts one process per instance, writes one UTF-8 JSON object per line to standard input, and reads one reply per line from standard output. The plugin reserves standard output for the protocol and flushes each reply. Calls are sequential and each line fits within 4 MiB including its newline. The reply deadline is two seconds for a write and 30 seconds for other calls.

| Request from Lightshow | Expected response |
|---|---|
| `{"op":"hello","version":1,"config":null}` | `{"type":"hello","version":1}` after validating the version and configuration |
| `{"op":"inventory"}` | `{"type":"inventory","fixtures":[{"id":"wash","name":"Front wash","capabilities":{"rgb":true}}]}` |
| `{"op":"start"}` | `{"type":"ok"}` once the output is open |
| `{"op":"write","revision":12,"fixtures":{"wash":{"beam":{"mode":"lit","rgb":[255,128,0],"level":255}}}}` | `{"type":"written","errors":[]}` or a list of device errors in `errors`, each with an `id` and a `message` |
| `{"op":"stop"}` | `{"type":"ok"}` after the output stops |
| `{"op":"setup","command":{"page":"open"}}` | `{"type":"setup","info":{"page":{"title":"Outputs","controls":[]}}}` for a plugin that supplies this configuration page |

Any operation can return `{"type":"error","error":{"retryable":true,"message":"…"}}`. The host passes its selected language as `LIGHTSHOW_LANG=en` or `LIGHTSHOW_LANG=fr` to output processes.

Each frame is a complete snapshot identified by a revision. Each output receives the latest state for its own fixtures and may repeat or skip revisions. A dark beam is `{"mode":"dark"}`. For a lit beam, RGB sets the color and `level` sets intensity from 0 to 255.

Capabilities are `rgb`, `dimmer`, `pan_tilt`, `strobe` and the `gobos` list. Omitted capabilities default to false or an empty list. Optional commands are `pan_tilt`, `strobe_hz` and `gobo`. The current engine supplies color and intensity.

The serialized types, Rust `EffectOutput` trait and service loop are in the [plugin interface](src/effect_output.rs). [Hue and simulation](src/effect_plugins.rs) provide two implementations. The [dispatcher](src/output.rs) uses the same process transport for built-in plugins and plugins installed by manifest. The [configuration page types](src/setup_page.rs) describe the controls a plugin can return through `setup`.
