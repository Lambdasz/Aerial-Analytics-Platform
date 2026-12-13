#!/usr/bin/env node
/**
 * Builds the plugins in this repository and packs them as installable zips.
 * The app itself ships without plugins: users install a plugin's zip from
 * the Plugin Manager.
 *
 *   node scripts/plugins.mjs build [--if-missing]   (npm run plugins:build)
 *   node scripts/plugins.mjs pack                   (npm run plugins:pack)
 *
 * build: compiles every Rust plugin (runtime.type "binary" with a Cargo.toml)
 *   in release mode and copies its binary to the path in `runtime.entrypoint`
 *   (with ".exe" on Windows). All plugins share one target folder,
 *   `plugins/target`, so common crates compile once. The binary name is the
 *   entrypoint's file name, built with `--bin`, because some crates also hold
 *   an `experiment` binary. A crate can name cargo features for this build
 *   in `[package.metadata.aap] release-features` (Modules 7 and 8 turn on `onnx`). With --if-missing, only plugins whose binary is
 *   missing are built and a failure is a warning, so `npm run tauri dev`
 *   still starts.
 *
 * pack: writes one zip per plugin to `plugins/dist/`, named
 *   `<id>-<version>-<os>-<arch>.zip`, with `plugin.yaml` at the root and only
 *   what the plugin needs at run time: its binary or script, `bridge/`,
 *   `models/` without weight files (weights are downloaded by the app),
 *   `config.yaml` and the dependencies file. Fails when a binary plugin has
 *   no binary; run `build` first. Needs the `zip` command.
 *
 * Set AAP_SKIP_PLUGIN_BUILD=1 to make both commands do nothing.
 */
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { load as loadYaml } from "js-yaml";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const pluginsDir = path.join(root, "plugins");
const targetDir = path.join(pluginsDir, "target");
const distDir = path.join(pluginsDir, "dist");
const exe = process.platform === "win32" ? ".exe" : "";

/** Run-time files and folders copied when a plugin has them. */
const RUNTIME_EXTRAS = ["bridge", "models", "config.yaml"];
/** Model weights: too large to bundle, and not in git. */
const WEIGHT_FILE = /\.(onnx|pt|pth|ckpt|safetensors|h5)$/i;

function readPlugins() {
  return fs
    .readdirSync(pluginsDir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => path.join(pluginsDir, entry.name))
    .filter((dir) => fs.existsSync(path.join(dir, "plugin.yaml")))
    .map((dir) => {
      const contract = loadYaml(fs.readFileSync(path.join(dir, "plugin.yaml"), "utf8"));
      const runtime = contract?.runtime ?? {};
      return {
        dir,
        name: path.basename(dir),
        id: contract?.metadata?.id ?? path.basename(dir),
        version: contract?.metadata?.version ?? "0.0.0",
        type: runtime.type,
        entrypoint: runtime.entrypoint,
        dependenciesFile: runtime.dependencies_file ?? null,
        isRust: runtime.type === "binary" && fs.existsSync(path.join(dir, "Cargo.toml")),
      };
    });
}

/** Path of a binary plugin's built binary, with the platform suffix. */
function binaryPath(plugin) {
  return path.join(plugin.dir, plugin.entrypoint + exe);
}

/** Features listed in a crate's `[package.metadata.aap] release-features`. */
function releaseFeatures(plugin) {
  const result = spawnSync(
    "cargo",
    [
      "metadata",
      "--format-version",
      "1",
      "--no-deps",
      "--manifest-path",
      path.join(plugin.dir, "Cargo.toml"),
    ],
    { encoding: "utf8", shell: process.platform === "win32" },
  );
  if (result.status !== 0) return [];
  const metadata = JSON.parse(result.stdout);
  const features = metadata.packages?.[0]?.metadata?.aap?.["release-features"];
  return Array.isArray(features) ? features : [];
}

function build({ ifMissing }) {
  const failures = [];
  for (const plugin of readPlugins().filter((p) => p.isRust)) {
    if (ifMissing && fs.existsSync(binaryPath(plugin))) continue;
    const bin = path.basename(plugin.entrypoint);
    const features = releaseFeatures(plugin);
    const featureArgs = features.length > 0 ? ["--features", features.join(",")] : [];
    console.log(
      `plugins: building ${plugin.name} (${bin}${features.length ? `, ${features}` : ""})`,
    );
    const result = spawnSync(
      "cargo",
      [
        "build",
        "--release",
        "--bin",
        bin,
        ...featureArgs,
        "--manifest-path",
        path.join(plugin.dir, "Cargo.toml"),
      ],
      {
        stdio: "inherit",
        env: { ...process.env, CARGO_TARGET_DIR: targetDir },
        shell: process.platform === "win32",
      },
    );
    if (result.status !== 0) {
      failures.push(plugin.name);
      continue;
    }
    // Copied straight away: every crate's binary is called `main`, so the
    // next build would overwrite this one in the shared target folder.
    const destination = binaryPath(plugin);
    fs.mkdirSync(path.dirname(destination), { recursive: true });
    fs.copyFileSync(path.join(targetDir, "release", bin + exe), destination);
    fs.chmodSync(destination, 0o755);
  }
  if (failures.length > 0) {
    const message = `plugins: could not build ${failures.join(", ")}`;
    if (ifMissing) {
      console.warn(`${message}; those plugins will show as unhealthy.`);
    } else {
      console.error(message);
      process.exit(1);
    }
  }
}

function copyRecursive(from, to) {
  const stat = fs.statSync(from);
  if (stat.isDirectory()) {
    fs.mkdirSync(to, { recursive: true });
    for (const name of fs.readdirSync(from)) {
      if (name === "__pycache__" || name === ".venv") continue;
      copyRecursive(path.join(from, name), path.join(to, name));
    }
  } else if (!WEIGHT_FILE.test(from)) {
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.copyFileSync(from, to);
    fs.chmodSync(to, stat.mode);
  }
}

/** `linux-x86_64`, `windows-x86_64`, `macos-aarch64`, … */
function platformTag() {
  const os = { win32: "windows", darwin: "macos" }[process.platform] ?? process.platform;
  const arch = { x64: "x86_64", arm64: "aarch64" }[process.arch] ?? process.arch;
  return `${os}-${arch}`;
}

function pack() {
  fs.rmSync(distDir, { recursive: true, force: true });
  fs.mkdirSync(distDir, { recursive: true });
  const work = fs.mkdtempSync(path.join(distDir, ".work-"));
  const missing = [];
  try {
    for (const plugin of readPlugins()) {
      const files = ["plugin.yaml", ...RUNTIME_EXTRAS];
      if (plugin.type === "binary") {
        if (!fs.existsSync(binaryPath(plugin))) {
          missing.push(plugin.name);
          continue;
        }
        files.push(plugin.entrypoint + exe);
      } else {
        files.push(plugin.entrypoint);
      }
      if (plugin.dependenciesFile) files.push(plugin.dependenciesFile);
      const staging = path.join(work, plugin.name);
      for (const file of files) {
        const from = path.join(plugin.dir, file);
        if (fs.existsSync(from)) copyRecursive(from, path.join(staging, file));
      }
      const zipName = `${plugin.id}-${plugin.version}-${platformTag()}.zip`;
      // -X: no extra file attributes, -y: keep links as links; entries are
      // relative to the staging folder, so plugin.yaml sits at the root.
      const result = spawnSync("zip", ["-q", "-r", "-X", "-y", path.join(distDir, zipName), "."], {
        cwd: staging,
        stdio: "inherit",
      });
      if (result.error || result.status !== 0) {
        console.error(`plugins: could not zip ${plugin.name} (is the \`zip\` command installed?)`);
        process.exit(1);
      }
      console.log(`plugins: packed ${zipName}`);
    }
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
  if (missing.length > 0) {
    console.error(
      `plugins: no binary for ${missing.join(", ")}; run \`npm run plugins:build\` first`,
    );
    process.exit(1);
  }
}

const [command, ...flags] = process.argv.slice(2);
if (process.env.AAP_SKIP_PLUGIN_BUILD === "1") {
  console.log(`plugins: AAP_SKIP_PLUGIN_BUILD=1, skipping ${command}`);
} else if (command === "build") {
  build({ ifMissing: flags.includes("--if-missing") });
} else if (command === "pack") {
  pack();
} else {
  console.error("usage: node scripts/plugins.mjs build [--if-missing] | pack");
  process.exit(2);
}
