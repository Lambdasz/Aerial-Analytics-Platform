# Tree Canopy Density (Rust Mock Plugin)

> **Demo plugin.** It returns fixed sample metrics (87 trees, 54.2% canopy) and placeholder artifacts for any input, including a missing file. Its `plugin.yaml` carries the `demo` tag, so the app discovers it **disabled**; enable it in the Plugin Manager only to exercise the plugin pipeline.

This plugin demonstrates a high-performance **native compiled binary** analytical plugin for the **Aerial Analytics Platform**.

It implements the unified `plugin.yaml` contract and standard CLI interface (`--healthcheck`, `--input`, `--output`) as Python plugins, using YAML for execution payloads/results while compiling directly to native machine code for maximum throughput.

---

## Plugin Specification

- **Plugin ID:** `tree-canopy-density`
- **Runtime:** `binary`
- **Entrypoint:** `bin/mock_rust`
- **Category:** `tree_detection`

---

## Building the Binary

### Linux / macOS

```bash
# From workspace root:
cargo build --release --manifest-path plugins/mock_rust/Cargo.toml
mkdir -p plugins/mock_rust/bin
cp plugins/mock_rust/target/release/mock_rust plugins/mock_rust/bin/
```

### Windows (PowerShell)

```powershell
cargo build --release --manifest-path plugins\mock_rust\Cargo.toml
if (!(Test-Path plugins\mock_rust\bin)) { New-Item -ItemType Directory -Path plugins\mock_rust\bin }
Copy-Item plugins\mock_rust\target\release\mock_rust.exe plugins\mock_rust\bin\
```

---

## Testing & Validation

### Healthcheck

```bash
./plugins/mock_rust/bin/mock_rust --healthcheck
# Output: {"status":"healthy","plugin_id":"tree-canopy-density","version":"1.0.0","runtime":"binary","compiler":"rustc"}
```

### Execution Run

Extract `examples.payload` from `plugins/mock_rust/plugin.yaml` into `/tmp/rust_payload.yaml` (or supply any valid `payload.yaml`), then run:

```bash
./plugins/mock_rust/bin/mock_rust \
  --input /tmp/rust_payload.yaml \
  --output /tmp/rust_test_result.yaml
```

### Schema Validation

```bash
check-jsonschema --schemafile schemas/plugin.schema.yaml plugins/mock_rust/plugin.yaml
check-jsonschema --schemafile schemas/execution_payload.schema.yaml /tmp/rust_payload.yaml
check-jsonschema --schemafile schemas/execution_result.schema.yaml /tmp/rust_test_result.yaml
```

---

## Specifications & Documentation

For the full field-by-field schema reference of the unified `plugin.yaml` contract and `examples.payload` / `examples.result` fixtures, refer to:

- [`plugins/template/README.md`](../template/README.md#field-reference-unified-pluginyaml--execution-io)
- [`schemas/`](../../schemas/)
