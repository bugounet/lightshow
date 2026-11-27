# Lightshow for Philips Hue

Lightshow is a Windows lighting desk written in Rust for DJs who mix with rekordbox. Effects follow the beat and use each light's position in the room. The desk keeps the lights synchronized while rekordbox is in the foreground. Philips Hue Entertainment and a simulator for virtual lights are built in. The native Win32 interface is available in English and French.

## Build on Windows

Install Rust and Cargo for Windows and the native build tools for your Rust target. For MSVC, install the Visual Studio C++ Build Tools and the Windows SDK. For the GNU target, use MinGW-w64 with GCC and Make.

The build compiles and statically links OpenSSL for Hue streaming. Install a native Windows Perl such as Strawberry Perl. Make `perl.exe` available on `PATH` or set `OPENSSL_SRC_PERL` to its full path.

Run these commands from the project directory in PowerShell.

```powershell
. .\scripts\use-rust.ps1
cargo build --release --locked --bin lightshow
```

The helper finds Cargo on `PATH` or in the user's Cargo installation. For a portable GNU x64 toolchain, set `LIGHTSHOW_RUST_TOOLS` to the directory containing `rustup\toolchains` and `mingw64` before running the helper. Cargo downloads any missing dependencies. Add `--offline` if they are already cached.

The default release executable is `target\release\lightshow.exe`. Open it directly or use `Lancer-Lightshow.cmd` from the project directory.

## Initial configuration

- **Simulated lighting.** Select the built-in simulator to try effects with virtual lights. The build and simulator both work without a Hue bridge or certificates. Lightshow saves fixture positions and settings under `%LOCALAPPDATA%\Lightshow`.
- **Spotify metadata (optional).** Register a Spotify Web API application and add `http://127.0.0.1:53682/callback/` to its redirect URIs. Run `.\scripts\Connect-Spotify.ps1 -ClientId YOUR_CLIENT_ID` from PowerShell and authorize access in the browser. The refresh token is encrypted for the current Windows account. [Spotify developer dashboard](https://developer.spotify.com/dashboard) · [Development mode requirements](https://developer.spotify.com/documentation/web-api/concepts/quota-modes)

### Connect a physical Hue bridge

1. Sign in to the Philips Hue Developer Program and open the *Using HTTPS* guide. Copy the root certificate for your bridge into a plain ASCII text file named `roots.pem`. You can include both supported roots, `root-bridge` and `Hue Root CA 01`, in the same file. Keep each complete block, including its `-----BEGIN CERTIFICATE-----` and `-----END CERTIFICATE-----` lines. [Philips Hue HTTPS guide](https://developers.meethue.com/application-guides/using-https/)
2. From the folder containing `roots.pem`, run the following PowerShell commands under the Windows account that runs Lightshow.

   ```powershell
   $hueDirectory = Join-Path $env:LOCALAPPDATA 'Lightshow\Hue'
   New-Item -ItemType Directory -Force -Path $hueDirectory | Out-Null
   Copy-Item -LiteralPath '.\roots.pem' -Destination (Join-Path $hueDirectory 'roots.pem')
   ```

3. In Lightshow, pair each bridge using its physical button. Select or create an Entertainment area on that bridge.

## How the desk works

- **Music sources.** Lightshow takes tempo and beat position from rekordbox over Ableton Link. When no Link peer is available, it estimates the beat from the selected Windows output. Spotify and system audio use WASAPI loopback, which captures all audio routed to that device. A microphone and a manual clock are also available. [Built-in input connectors](src/input_plugins/mod.rs)
- **Cues and effects.** Each cue stores its tempo and audio sources, fixture and output selections, pad assignments and effect settings. Waves and rotations follow the room layout. Screen effects sample a selected region, and drops temporarily override the background effect. The preview and lighting outputs receive the same rendered colors. [Scenario format and installation](SCENARIOS.md)
- **Lighting outputs.** The Hue connector sends synchronized colors to the channels in each bridge's Entertainment area. Additional ambient lights receive slower color changes over HTTPS. External output plugins have their own device inventories and can be installed per Windows user. [Output plugin interface and installation](CONTRAT-SORTIES-EFFET.md)

## License

Lightshow’s original code, scripts, scenarios, examples and documentation are available under the [MIT License](LICENSE). You may use, modify and redistribute them, including commercially, provided you keep the copyright and permission notice. This includes original contributions made with ChatGPT to the extent the contributors hold the rights. Third-party material in generated code retains its applicable license. [OpenAI Europe Terms of Use](https://openai.com/policies/eu-terms-of-use/) · [OpenAI Service Terms, section 4](https://openai.com/policies/service-terms/)

For a Windows release, run `.\scripts\Copy-LicenseNotices.ps1` in the same PowerShell session used to build it. Include the resulting `target\release\licenses` folder alongside `lightshow.exe`. [Third-party notices](THIRD-PARTY.md)
