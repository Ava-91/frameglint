# Frameglint

**Make moments move.**

Frameglint is a lightweight, local-first desktop application for turning video clips into optimized GIFs. It is built with Rust and uses an existing FFmpeg installation for conversion.

## Current status

Frameglint is at an early development stage. The first implementation provides a native desktop shell, video metadata inspection, configurable trim and output settings, and local GIF export.

## Features

- Native desktop interface built with [egui](https://github.com/emilk/egui).
- Select local MP4, MOV, MKV, WebM and AVI files.
- Read video dimensions and duration with FFprobe.
- Set a start time, clip duration, frame rate and output width.
- Generate a GIF with an optimized palette using FFmpeg.
- Keep video processing on your computer; no upload or account is required.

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
```

GitHub Actions runs these checks and builds the release executable on Windows for pushes and pull requests targeting `main`.

## License

Frameglint is licensed under the MIT License. See [LICENSE](LICENSE).

FFmpeg is a separate project with its own licensing terms. Frameglint invokes the FFmpeg executable installed by the user and does not redistribute it.
