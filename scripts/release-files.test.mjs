// node --test "scripts/*.test.mjs"

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, test } from "node:test";

import { collectReleaseFiles, releaseArtifacts } from "./release-files.mjs";

const VERSION = "1.2.3";
/** What the signing job takes: Windows x64, macOS universal, Linux x64 .deb only. */
const SIGNED = ["desktop-windows-x64", "desktop-macos-universal", "desktop-linux-x64"];
const DEB = "UUMail-linux-amd64.deb";

let root;
let unpacked;
let files;

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "release-files-"));
  unpacked = join(root, "unpacked");
  files = join(root, "files");
  mkdirSync(files);
  for (const artifact of SIGNED) {
    mkdirSync(join(unpacked, artifact), { recursive: true });
    for (const name of releaseArtifacts(VERSION)[artifact])
      writeFileSync(join(unpacked, artifact, name), `${artifact}/${name}`);
  }
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

const collect = (artifacts = SIGNED) => collectReleaseFiles(unpacked, files, VERSION, artifacts);

test("takes each artifact's own files", () => {
  collect();
  const all = SIGNED.flatMap((artifact) => releaseArtifacts(VERSION)[artifact]);
  assert.deepEqual(readdirSync(files).sort(), all.sort());
  assert.equal(
    readFileSync(join(files, "UUMail-windows-x64-setup.exe"), "utf8"),
    "desktop-windows-x64/UUMail-windows-x64-setup.exe",
  );
});

test("the Debian package uses the canonical amd64 asset name", () => {
  assert.ok(releaseArtifacts(VERSION)["desktop-linux-x64"].includes(DEB));
});

test("a Linux build can't bring along a Windows setup", () => {
  writeFileSync(join(unpacked, "desktop-linux-x64", "UUMail-windows-x64-setup.exe"), "swapped");
  assert.throws(() => collect(), /desktop-linux-x64 carries files it shouldn't/);
  assert.deepEqual(readdirSync(files), [], "nothing copied");
});

test("one build can't bring along another one's files or a signature", () => {
  writeFileSync(join(unpacked, "desktop-macos-universal", DEB), "swapped");
  assert.throws(() => collect(), /carries files it shouldn't/);
  rmSync(join(unpacked, "desktop-macos-universal", DEB));
  writeFileSync(join(unpacked, "desktop-linux-x64", `UUMail-Setup-${VERSION}.exe.sig`), "forged");
  assert.throws(() => collect(), /carries files it shouldn't/);
});

test("a name that is already there stays as it is", () => {
  writeFileSync(join(files, DEB), "first");
  assert.throws(() => collect(), /already in the release/);
  assert.equal(readFileSync(join(files, DEB), "utf8"), "first");
});

test("only the named artifacts, all of their files, and plain files", () => {
  mkdirSync(join(unpacked, "release-evil"));
  assert.throws(() => collect(), /Expected the artifacts/);
  assert.throws(() => collect([...SIGNED, "release-evil"]), /Unknown artifacts: release-evil/);
  rmSync(join(unpacked, "release-evil"), { recursive: true });

  rmSync(join(unpacked, "desktop-linux-x64", DEB));
  assert.throws(() => collect(), new RegExp(`lacks ${DEB}`));
  mkdirSync(join(unpacked, "desktop-linux-x64", DEB));
  assert.throws(() => collect(), /isn't a plain file/);
});

test("the published release takes signatures and APK from their own artifacts", () => {
  const all = [...SIGNED, "release-signatures", "release-android"];
  for (const artifact of all.slice(SIGNED.length)) {
    mkdirSync(join(unpacked, artifact));
    for (const name of releaseArtifacts(VERSION)[artifact]) writeFileSync(join(unpacked, artifact, name), name);
  }
  assert.ok(releaseArtifacts(VERSION)["release-signatures"].includes(`UUMail-Setup-${VERSION}.exe.sig`));
  collect(all);
  assert.ok(readdirSync(files).includes("UUMail-android.apk"));
});

test("a link instead of a file fails", (t) => {
  const deb = join(unpacked, "desktop-linux-x64", DEB);
  rmSync(deb);
  try {
    symlinkSync(join(unpacked, "desktop-windows-x64", "UUMail-windows-x64-setup.exe"), deb);
  } catch {
    t.skip("no symbolic links here");
    return;
  }
  assert.throws(() => collect(), /isn't a plain file/);
});
