# Lightshow third-party notices

## Components in the Windows build

| Component | License and notices |
| --- | --- |
| Rust packages | The 15 registry packages pinned in `Cargo.lock`, including build dependencies, all offer MIT terms. The Unicode data in `unicode-ident` also carries the Unicode License v3. The notices give each package’s version and reproduce the applicable texts. [Rust dependency notices](assets/licenses/rust-dependencies.txt) |
| OpenSSL 4.0.3 | `openssl-src` builds the native library that Lightshow links statically for Hue streaming. [Apache License 2.0](assets/openssl/LICENSE.txt) · [OpenSSL credits](assets/openssl/THIRD-PARTY.txt) |
| Gidole Regular | Copyright 2015 The Gidole Project Authors. Embedded under the SIL Open Font License 1.1. [Gidole copyright and license](assets/fonts/gidole/OFL.txt) |
| Chakra Petch SemiBold | Copyright 2018 The Chakra Petch Project Authors. Embedded under the SIL Open Font License 1.1. [Chakra Petch copyright and license](assets/fonts/chakra-petch/OFL.txt) |
| Rust standard library | The release notices include the copyright report and license texts from the Rust toolchain used for the build, in the `rust` subdirectory. [Rust licensing](https://rust-lang.org/policies/licenses/) |

## Philips Hue bridge certificates

Physical bridge users obtain the root certificates from Signify and install them in `%LOCALAPPDATA%\Lightshow\Hue\roots.pem`. Lightshow reads the file when it connects to a bridge. The certificates are distributed separately under Signify’s terms. [Hue HTTPS guide](https://developers.meethue.com/application-guides/using-https/) · [Signify’s developer terms](https://developers.meethue.com/terms-of-use-and-conditions/)

| Root certificate | SHA-256 fingerprint of the DER certificate |
| --- | --- |
| Philips Hue, `root-bridge` | `F0BD8E6509E82F774D63BC009D5388C969FE3DCF7D6D541D6351B72B898D8ACF` |
| Signify Hue, `Hue Root CA 01` | `D8B89448B2AF8E1676185AC07219EE9DCBC8F01C122A026A2A4B7B5CFE0328B8` |

## Optional Ableton Link interoperability test

The shipping application reads the Link protocol in Rust. Only the separate interoperability test builds against the Ableton Link SDK. Its script fetches Link 3.1.5 and the Asio submodule into the local build directory. If you distribute the SDK-linked test binaries under the SDK’s open-source license, include the GPL notices, make the corresponding source available as required by the GPL and retain the applicable submodule notices. [Ableton Link 3.1.5 license (GPL-2.0-or-later)](https://github.com/Ableton/link/blob/Link-3.1.5/LICENSE.md)

## Preparing release notices

The `licenses` folder installed beside the executable contains Lightshow’s [MIT License](LICENSE), this index and the upstream texts. Refresh the Rust package notices when `Cargo.lock` changes, and regenerate the release folder with the toolchain that built the executable.
