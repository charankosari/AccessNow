# Contributing to AccessNow

Thanks for helping! Everything runs locally: no accounts, keys or paid services are needed to build, run or test.

## Build and run

1. Install Rust: https://rustup.rs
2. Linux only: install the packages listed in the README (*Linux* section).
3. Run it:
   ```
   cargo run --release
   ```
   The window appears, with a first-start setup card. Turn on *Share on the internet* to test the free
   Cloudflare tunnel. `cloudflared` is downloaded automatically into the settings folder the first time.
4. Open the address shown in the window on your phone or another browser, then enter the ID and password.

Useful variants:
- `cargo run --release -- --config test.json` uses a separate settings file, so it does not change your real ID or password.
- `cargo check --no-default-features` checks the relay-only build (used by the Dockerfile).
- `cargo run --release -- relay --port 8080` runs only the relay and web viewer.

## Windows setup wizard

`installer/accessnow.iss` builds `dist/AccessNow-Setup.exe` with the free [Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install JRSoftware.InnoSetup`):
```
cargo build --release
"%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" installer/accessnow.iss
```

## Where things are

See *How it works (code map)* in the README. The web viewer (`web/`) is plain HTML/CSS/JS embedded into the binary,
so rebuild after changing it.

## Pull requests

- Keep each change focused, and describe how you tested it (which OS, which browser or phone).
- Run `cargo build --release` and `cargo clippy` before opening the PR. The GitHub Actions workflow builds Windows and Linux.
- Security-sensitive changes (auth, input injection, tunnel) need a clear explanation of the risk.

## Reporting security problems

Please don't open a public issue for a vulnerability. Contact the maintainers privately first.

## Releases

Push a tag like `v0.2.0`. The workflow builds Windows and Linux binaries and attaches them to a GitHub Release.
