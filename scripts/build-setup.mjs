// Builds UUMail for this system, under the names the release publishes:
//
//   pnpm build:setup                                  Windows x64: UUMail-windows-x64-setup.exe
//   pnpm build:setup --target aarch64-pc-windows-msvc Windows on ARM: UUMail-windows-arm64-setup.exe
//   pnpm build:setup                                  macOS: one universal setup (Apple chip and Intel)
//   pnpm build:setup                                  Linux x64 or arm64: packages, portable folder
//
// Without --target, Windows builds for the PC it runs on (an ARM PC makes the ARM setup).
// Windows writes into target/release, as it always did. macOS and Linux write into target/setup:
//
//   UUMail-macos-universal.dmg              the setup app to download
//   UUMail-update-macos-universal           the same setup program on its own, for updates
//   UUMail-linux-<x64|arm64>.deb / .rpm     Tauri's packages, installed system-wide
//   UUMail-linux-<x64|arm64>-portable.tar.gz  the unpacked AppImage in a folder, runs in place
//   UUMail-update-linux-x64.AppImage        the per-user Linux setup (x64 only), which UUMail
//                                            installed by it downloads for its updates
//
// On Windows and macOS the download is UUMail's own setup with the app packed inside. On Linux
// new installs come from the .deb/.rpm (or the AUR, built from the .deb); the setup AppImage is
// only still built so that copies it installed before keep updating.
//
// Nothing is signed by Apple (there is no developer account): both app bundles get an ad-hoc
// signature, which Apple chips need to run them at all.
//
// With TAURI_SIGNING_PRIVATE_KEY (and _PASSWORD) set, whatever the updater downloads is also
// signed for it: a copy under the versioned name installed apps expect in the signature
// (scripts/release-feeds.mjs) gets signed, which leaves `<versioned name>.sig` next to the file.

import { execFileSync, execSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { signedName, updateAsset } from "./release-feeds.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const run = (command, env = {}) => execSync(command, { cwd: root, stdio: "inherit", env: { ...process.env, ...env } });
/** Runs a program with its arguments as they are, no shell in between. */
const exec = (file, args, options = {}) =>
  execFileSync(file, args, {
    cwd: root,
    stdio: "inherit",
    ...options,
    env: { ...process.env, ...options.env },
  });

// Keep the update-signing key out of the app build. Only `tauri signer sign` needs it; the builds
// below run thousands of third-party build scripts (Cargo build.rs, npm) that would otherwise see it
// in their environment. This mirrors the Android build, which signs in a separate step for the same
// reason. Captured here and removed from the environment, then handed only to the signing command.
const signingKey = process.env.TAURI_SIGNING_PRIVATE_KEY;
const signingPassword = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "";
delete process.env.TAURI_SIGNING_PRIVATE_KEY;
delete process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;

const { version } = JSON.parse(readFileSync(join(root, "apps/desktop/src-tauri/tauri.conf.json"), "utf8"));
// It ends up in file names and, on Windows, in a shell command line (signForUpdater).
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(version)) throw new Error(`Unexpected version ${version}`);
const targetDir = process.env.CARGO_TARGET_DIR || join(root, "target");
const option = (name) => {
  const index = process.argv.indexOf(name);
  return index > 0 ? process.argv[index + 1] : undefined;
};

// Safety net against a future refactor: the builds must never run with the signing key in reach.
if (process.env.TAURI_SIGNING_PRIVATE_KEY || process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
  throw new Error("The update-signing key must be removed from the environment before building.");
}

/**
 * Signs `file` (under its release name) for the updater of each platform key: a copy under the
 * name that platform's installed apps expect in the signature is signed and removed again, which
 * leaves `<that name>.sig` next to the file.
 */
function signForUpdater(file, ...platforms) {
  if (!signingKey) return;
  for (const platform of platforms) {
    const copy = join(dirname(file), signedName(platform, version));
    console.log(`\n▸ Signing ${file} for the updater (${platform}, as ${signedName(platform, version)})`);
    copyFileSync(file, copy);
    const env = { TAURI_SIGNING_PRIVATE_KEY: signingKey, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: signingPassword };
    try {
      // pnpm is a .cmd on Windows, so it goes through the shell there, as the builds do.
      if (process.platform === "win32") run(`pnpm --filter @uumail/desktop exec tauri signer sign "${copy}"`, env);
      else exec("pnpm", ["--filter", "@uumail/desktop", "exec", "tauri", "signer", "sign", copy], { env });
    } finally {
      rmSync(copy, { force: true });
    }
  }
}

/** Windows targets, the platform key their updater looks up and the release file. */
const WINDOWS_TARGETS = { "x86_64-pc-windows-msvc": "windows-x86_64", "aarch64-pc-windows-msvc": "windows-aarch64" };

function buildWindows() {
  const explicit = option("--target");
  const target = explicit ?? (process.arch === "arm64" ? "aarch64-pc-windows-msvc" : "x86_64-pc-windows-msvc");
  const platform = WINDOWS_TARGETS[target];
  if (!platform) {
    throw new Error(`Unknown Windows target ${target}; use one of ${Object.keys(WINDOWS_TARGETS).join(", ")}`);
  }
  // Cargo puts a build for an explicit --target into a folder of its own.
  const built = explicit ? join(targetDir, target, "release") : join(targetDir, "release");
  // pnpm is a .cmd on Windows, so these go through the shell; the target is one of the names above.
  const targetArg = explicit ? ` --target ${target}` : "";
  console.log(`\n▸ Building UUMail ${version} for ${target}`);
  run(`pnpm --filter @uumail/desktop tauri build --no-bundle${targetArg}`);
  const app = join(built, "uumail-desktop.exe");
  if (!existsSync(app)) throw new Error(`Missing ${app}`);

  console.log("\n▸ Packing it into the setup");
  run(`pnpm --filter @uumail/setup tauri build --no-bundle${targetArg}`, { UUMAIL_SETUP_PAYLOAD: app });

  // Every Windows setup lands in target/release, as it always did.
  const release = join(targetDir, "release");
  mkdirSync(release, { recursive: true });
  const setup = join(release, updateAsset(platform));
  copyFileSync(join(built, "uumail-setup.exe"), setup);

  signForUpdater(setup, platform);
  console.log(`\n✧ ${setup}`);
}

/** Signs an app bundle ad hoc ("-" = no certificate) and checks the result. */
function adHocSign(path, identifier) {
  const args = ["--force", "--sign", "-", "--timestamp=none"];
  if (identifier) args.push("--identifier", identifier);
  exec("codesign", [...args, path]);
  exec("codesign", ["--verify", "--strict", "--verbose=2", path]);
}

/** One build for both kinds of Mac: Tauri builds each and joins them with lipo. */
const MAC_TARGET = "universal-apple-darwin";

function buildMac() {
  const target = option("--target") ?? MAC_TARGET;
  if (target !== MAC_TARGET) throw new Error(`The macOS setup is built as ${MAC_TARGET} only, not ${target}`);
  const bundles = join(targetDir, target, "release", "bundle", "macos");
  const out = join(targetDir, "setup");
  mkdirSync(out, { recursive: true });

  console.log(`\n▸ Building UUMail ${version} for ${target}`);
  rmSync(join(bundles, "UUMail.app"), { recursive: true, force: true });
  exec("pnpm", ["--filter", "@uumail/desktop", "tauri", "build", "--bundles", "app", "--target", target]);
  const app = join(bundles, "UUMail.app");
  if (!existsSync(app)) throw new Error(`Missing ${app}`);
  adHocSign(app);

  console.log("\n▸ Packing it into the setup");
  rmSync(join(bundles, "UUMail Setup.app"), { recursive: true, force: true });
  exec("pnpm", ["--filter", "@uumail/setup", "tauri", "build", "--bundles", "app", "--target", target], {
    env: { UUMAIL_SETUP_PAYLOAD: app },
  });
  const setupApp = join(bundles, "UUMail Setup.app");
  if (!existsSync(setupApp)) throw new Error(`Missing ${setupApp}`);
  adHocSign(setupApp);

  // The updater downloads the setup program on its own: one file, checked as a whole. The same
  // universal program serves both kinds of Mac.
  const program = readdirSync(join(setupApp, "Contents", "MacOS"))[0];
  const update = join(out, updateAsset("darwin-aarch64"));
  rmSync(update, { force: true });
  copyFileSync(join(setupApp, "Contents", "MacOS", program), update);
  adHocSign(update, "app.uumail.setup");

  console.log("\n▸ Making the disk image");
  const stage = join(out, "dmg-universal");
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage);
  exec("ditto", [setupApp, join(stage, "UUMail Setup.app")]);
  const dmg = join(out, "UUMail-macos-universal.dmg");
  rmSync(dmg, { force: true });
  exec("hdiutil", ["create", "-volname", "UUMail Setup", "-srcfolder", stage, "-format", "UDZO", "-ov", dmg]);
  rmSync(stage, { recursive: true, force: true });

  // Installed apps on Apple chips and on Intel each expect their own name in the signature.
  signForUpdater(update, "darwin-aarch64", "darwin-x86_64");
  console.log(`\n✧ ${dmg}\n✧ ${update}`);
}

/** Linux processors: the name in the release files and the one Tauri's updater uses. */
const LINUX_ARCHES = { x64: { label: "amd64", arch: "x86_64" }, arm64: { label: "arm64", arch: "aarch64" } };

/**
 * Tauri names the .deb/.rpm package after the product, in kebab case, which would turn "UUMail"
 * into "uw-u-mail". Built as "uumail" instead; the menu entry still says UUMail. The package
 * name is what UUMail asks dpkg and rpm about before updating itself (`PACKAGE` in updates.rs).
 */
const PACKAGE_CONFIG = {
  productName: "uumail",
  bundle: {
    linux: {
      deb: { desktopTemplate: join(root, "apps/desktop/src-tauri/linux/uumail.desktop"), section: "mail" },
      rpm: { desktopTemplate: join(root, "apps/desktop/src-tauri/linux/uumail.desktop") },
    },
  },
};

/** How to start the portable folder; it sits next to AppRun. */
function buildLinux() {
  const linux = LINUX_ARCHES[process.arch];
  if (!linux) throw new Error(`There's no UUMail for Linux on ${process.arch}.`);
  const bundleRoot = join(targetDir, "release", "bundle");
  const out = join(targetDir, "setup");
  mkdirSync(out, { recursive: true });

  // Only the .deb is published: no rpm, no AppImage setup, no portable folder.
  console.log(`\n▸ Building the .deb`);
  rmSync(bundleRoot, { recursive: true, force: true });
  exec("pnpm", [
    "--filter",
    "@uumail/desktop",
    "tauri",
    "build",
    "--bundles",
    "deb",
    "--config",
    JSON.stringify(PACKAGE_CONFIG),
  ]);
  const dir = join(bundleRoot, "deb");
  const built = readdirSync(dir).filter((name) => name.endsWith(".deb"));
  if (built.length !== 1) throw new Error(`Expected one .deb in ${dir}, found: ${built.join(", ")}`);
  const file = join(out, `UUMail-linux-${linux.label}.deb`);
  rmSync(file, { force: true });
  copyFileSync(join(dir, built[0]), file);
  signForUpdater(file, `linux-${linux.arch}-deb`);

  console.log(`\n✧ ${file}`);
}

if (process.platform === "win32") buildWindows();
else if (process.platform === "darwin") buildMac();
else if (process.platform === "linux") buildLinux();
else {
  console.error(`There's no UUMail setup for ${process.platform}.`);
  process.exit(1);
}
