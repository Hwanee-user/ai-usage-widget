# Building

- While testing in dev, build with `cargo build --release --features dev`, unless told otherwise. This enables dev-only menu options such as "Use fake data (dev only)".
- For normal releases, use plain `cargo build --release` (no `dev` feature).

## Build from source

Use `cargo build --release` on PCs with Visual Studio Build Tools and the Windows SDK.
On this PC, run `build-xwin.cmd` for an offline release build. It requires the Rust
`x86_64-pc-windows-msvc` toolchain and MSVC CRT and Windows SDK libraries already
cached by `cargo xwin cache xwin`.
