// Pack and install in a disposable consumer to test the same exports npm users receive.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const sdk = fileURLToPath(new URL("../", import.meta.url));
const repo = fileURLToPath(new URL("../../../", import.meta.url));
assert.ok(process.env.CANTONGRID_DESTINATION_URL, "Set the isolated PostgreSQL fixture connection");
assert.ok(process.env.npm_execpath, "Run this through npm");
const npm = (args, options) => execFileSync(process.execPath, [process.env.npm_execpath, ...args], options);

const directory = mkdtempSync(join(tmpdir(), "cantongrid-sdk-"));
try {
  const [pack] = JSON.parse(npm(["pack", "--json", "--pack-destination", directory], {
    cwd: sdk,
    encoding: "utf8",
  }));
  assert.deepEqual(pack.bundled, []);
  for (const path of ["README.md", "LICENSE", "NOTICE", "dist/index.js", "dist/index.d.ts"]) {
    assert.ok(pack.files.some(file => file.path === path), `Archive is missing ${path}`);
  }
  writeFileSync(join(directory, "package.json"), '{"name":"sdk-test-consumer","private":true}');
  npm(["install", "--offline", "--ignore-scripts", "--no-audit", "--no-fund", join(directory, pack.filename)], {
    cwd: directory,
    stdio: "inherit",
  });
  const entry = join(directory, "runtime.mjs");
  copyFileSync(join(sdk, "test", "runtime.mjs"), entry);
  execFileSync("cargo", [
    "test", "--offline", "--locked", "-p", "cantongrid-cli", "--test", "runtime",
    "typescript_sdk::npm_sdk_reads_and_resumes_through_the_runtime_api", "--", "--ignored", "--exact",
  ], {
    cwd: repo,
    stdio: "inherit",
    env: { ...process.env, CANTONGRID_SDK_TEST_ENTRY: entry, CANTONGRID_SDK_TEST_NODE: process.execPath },
  });
} finally {
  rmSync(directory, { recursive: true, force: true });
}
