# Aerial Analytics Plugin Template

Canonical Rust binary starter for plugins that run in the Aerial Analytics Platform.
It returns sample metrics, carries the `demo` tag, and is discovered disabled by default.

- **Plugin ID:** `template-analysis-plugin`
- **Version:** `1.2.0`
- **Runtime:** Rust binary (`bin/main`)

## Start a plugin

Copy this repository, then edit `plugin.yaml`:

1. Set `metadata.id`, `name`, `version`, `description`, and the category and tags.
2. Remove `demo` from `metadata.tags` when the plugin is ready to be enabled by default.
3. Add the plugin's user-facing settings under `parameters`.
4. Declare returned metric and artifact keys under `outputs`.
5. Replace the sample calculation in `src/main.rs` with the plugin's analysis.

Keep the command-line contract: `--healthcheck` must return success when the plugin is
ready, and `--input <payload.yaml> --output <result.yaml>` must read an execution payload
and write an execution result. The example implementation reads and writes YAML and reports
sample values; it does not analyze the input image or create artifacts.

## Build and run

Install Rust using [rustup](https://rustup.rs/), then build for the operating system and
architecture where the plugin will run:

```bash
cargo build --release --bin main
mkdir -p bin
cp target/release/main bin/main
```

On Windows, copy `target/release/main.exe` to `bin/main.exe`. Keep the binary executable on
Linux and macOS. The manifest entrypoint is `bin/main` (the platform adds `.exe` on Windows).

Run the health check:

```bash
./bin/main --healthcheck
```

To test analysis, extract `examples.payload` from `plugin.yaml` to a YAML file and run:

```bash
./bin/main --input payload.yaml --output result.yaml
```

The manifest and execution payload/result follow the platform schemas in the
[Aerial Analytics Platform repository](https://github.com/Lambdasz/Aerial-Analytics-Platform/tree/main/schemas).

## Package a plugin

Build a separate plugin bundle for each supported operating system and architecture. Put
`plugin.yaml` at the ZIP root and include the matching executable at `bin/main` (or
`bin/main.exe` on Windows), plus any runtime assets your plugin needs. Do not include Rust's
`target/` directory, source-only training files, or large model weights. Declare downloadable
weights under `assets:` in `plugin.yaml` so the app can ask before downloading them.

Install the ZIP through **Plugin Manager → Install plugin**. The plugin process receives an
execution payload and writes its result to the path supplied by the app.

## License

GNU General Public License v3.0 or later. See [LICENSE](../../LICENSE).
