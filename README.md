# Rust-Sniffer

Desktop disk-usage viewer. Scans a directory and draws a zoomable treemap of its
contents by size.

## Run

```sh
cargo run -- <directory>
```

Without an argument it scans the current directory. Scanning runs in the
background; symlinks are not followed.

## Controls

- Left click a directory cell: zoom into it.
- Right click any cell: go up one level.
- Depth slider: 1 to 12 rendered levels.
- Cancel: stop the current scan.
- Hover a cell: full path and size.

## Build

```sh
cargo build --release
```

The binary is `target/release/rust-sniffer` (`rust-sniffer.exe` on Windows).

## Release

Every push to the `Master` branch builds Windows x86_64 and ARM64 zips and
replaces the `latest` GitHub release. The publish step is skipped when the
commit is no longer the tip of `Master`.

## License

MIT. See [LICENSE](LICENSE).
