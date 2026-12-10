# Frameglint

**Make moments move.**

Frameglint is a lightweight, local-first desktop application for turning video clips into optimized GIFs. It is built with Rust and uses an existing FFmpeg installation for conversion.

## Features

- Native desktop interface built with Rust, eframe and egui.
- Select local MP4, MOV, MKV, WebM and AVI files.
- Read video dimensions and duration with FFprobe.
- Trim a clip with validated start and duration values.
- Control frame rate (1–60 FPS) and output width (64–1920 px).
- Preserve the source aspect ratio automatically.
- Choose Sierra, Bayer, Floyd–Steinberg or no dithering.
- Choose infinite looping or a GIF that plays once.
- Show live conversion progress and cancel an active conversion.
- Protect existing files: exports never silently overwrite an existing output.
- Keep all video processing on your computer; no upload or account is required.

## Requirements

- Rust stable toolchain (for building from source).
- FFmpeg and FFprobe installed and available on your system `PATH`.

Frameglint intentionally does not bundle FFmpeg. Install it separately and make sure both `ffmpeg` and `ffprobe` can be launched from a terminal.

## Build

```bash
git clone https://github.com/Ava-91/frameglint.git
cd frameglint
cargo run
```

For an optimized build:

```bash
cargo build --release
```

The executable is written to `target/release/`.

## Development checks

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

GitHub Actions runs formatting, Clippy, tests and a Windows release build for pushes and pull requests targeting `main`.

## Notes

- FFmpeg is an external runtime requirement and is not bundled.
- GIF files are limited to 256 palette colors by the format; palette generation and dithering help manage that limitation.
- Output files are not overwritten. Choose a new filename if the destination already exists.

## License

Frameglint is licensed under the MIT License. See [LICENSE](LICENSE).

FFmpeg is a separate project with its own licensing terms. Frameglint invokes the FFmpeg executable installed by the user and does not redistribute it.
