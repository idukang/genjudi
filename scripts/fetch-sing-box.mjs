import { chmodSync, existsSync, mkdirSync, rmSync, statSync, readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { join, resolve } from "node:path";

const SING_BOX_VERSION = "1.11.4";
const TARGET_ASSETS = {
  "aarch64-apple-darwin": {
    archive: `sing-box-${SING_BOX_VERSION}-darwin-arm64.tar.gz`,
    binName: "sing-box",
    outName: "sing-box-aarch64-apple-darwin",
    isZip: false,
    // 校验和固定取自 SagerNet/sing-box v1.11.4 官方发布资产（存档本身），
    // 任何 CDN 篡改或上游重打包都会在此处被拒绝。
    sha256: "f4349633befd75c972a5a958cbfb6236a1e20b585425ae7c3ec73e5fa29217c5",
  },
  "x86_64-apple-darwin": {
    archive: `sing-box-${SING_BOX_VERSION}-darwin-amd64.tar.gz`,
    binName: "sing-box",
    outName: "sing-box-x86_64-apple-darwin",
    isZip: false,
    sha256: "ba5ee4d4630b6cb36c24f0f33d7f9b790b185eceebc74818ca6ff1283bd5e94b",
  },
  "x86_64-pc-windows-msvc": {
    archive: `sing-box-${SING_BOX_VERSION}-windows-amd64.zip`,
    binName: "sing-box.exe",
    outName: "sing-box-x86_64-pc-windows-msvc.exe",
    isZip: true,
    sha256: "8a681dbd6fa84f03d41e9e8637a8ff4df3d1d209556585ebf004b48325f9d70e",
  },
};

function defaultHostTargets() {
  if (process.platform === "darwin") {
    return process.arch === "arm64" ? ["aarch64-apple-darwin"] : ["x86_64-apple-darwin"];
  }
  if (process.platform === "win32") {
    return ["x86_64-pc-windows-msvc"];
  }
  return [];
}

function parseTargetsArg(argv) {
  const idx = argv.indexOf("--targets");
  if (idx >= 0 && argv[idx + 1]) {
    return argv[idx + 1]
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
  }
  return defaultHostTargets();
}

async function fetchBinaryForTarget(target, binDir) {
  const spec = TARGET_ASSETS[target];
  if (!spec) {
    throw new Error(`Unsupported sing-box target triple: ${target}`);
  }
  const destPath = join(binDir, spec.outName);
  if (existsSync(destPath) && statSync(destPath).size > 1024 * 1024) {
    console.log(`[sing-box] already present: ${destPath}`);
    return;
  }

  const url = `https://github.com/SagerNet/sing-box/releases/download/v${SING_BOX_VERSION}/${spec.archive}`;
  console.log(`[sing-box] downloading ${url}`);
  const resp = await fetch(url, { redirect: "follow" });
  if (!resp.ok) {
    throw new Error(`Failed to download ${url}: HTTP ${resp.status}`);
  }
  const bytes = Buffer.from(await resp.arrayBuffer());
  const actual = createHash("sha256").update(bytes).digest("hex");
  if (actual !== spec.sha256) {
    throw new Error(
      `[sing-box] checksum mismatch for ${spec.archive}: expected ${spec.sha256}, got ${actual}`
    );
  }
  console.log(`[sing-box] checksum ok: ${spec.archive}`);
  const tmpDir = join(binDir, `.tmp-${target}`);
  rmSync(tmpDir, { recursive: true, force: true });
  mkdirSync(tmpDir, { recursive: true });

  const archivePath = join(tmpDir, spec.archive);
  const { writeFileSync, copyFileSync } = await import("node:fs");
  writeFileSync(archivePath, bytes);

  try {
    if (spec.isZip) {
      if (process.platform === "win32") {
        try {
          execFileSync("tar", ["-xf", archivePath, "-C", tmpDir], { stdio: "inherit" });
        } catch {
          execFileSync(
            "powershell",
            [
              "-NoProfile",
              "-Command",
              `Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::ExtractToDirectory('${archivePath.replaceAll("'", "''")}', '${tmpDir.replaceAll("'", "''")}')`,
            ],
            { stdio: "inherit" }
          );
        }
      } else {
        execFileSync("unzip", ["-oq", archivePath, "-d", tmpDir], { stdio: "inherit" });
      }
    } else {
      execFileSync("tar", ["-xzf", archivePath, "-C", tmpDir], { stdio: "inherit" });
    }
    const innerFolder = spec.archive.replace(/(\.tar\.gz|\.zip)$/, "");
    const extracted = join(tmpDir, innerFolder, spec.binName);
    if (!existsSync(extracted)) {
      throw new Error(`Expected binary not found in archive: ${extracted}`);
    }
    copyFileSync(extracted, destPath);
    if (!spec.isZip) {
      chmodSync(destPath, 0o755);
    }
    console.log(`[sing-box] ready: ${destPath}`);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function main() {
  const targets = parseTargetsArg(process.argv.slice(2));
  if (targets.length === 0) {
    console.log("[sing-box] no targets to fetch on this platform");
    return;
  }
  const binDir = resolve(process.cwd(), "src-tauri", "binaries");
  mkdirSync(binDir, { recursive: true });
  for (const target of targets) {
    await fetchBinaryForTarget(target, binDir);
  }
  if (process.platform === "darwin") {
    const arm64Bin = join(binDir, "sing-box-aarch64-apple-darwin");
    const x64Bin = join(binDir, "sing-box-x86_64-apple-darwin");
    const universalBin = join(binDir, "sing-box-universal-apple-darwin");
    if (existsSync(arm64Bin) && existsSync(x64Bin)) {
      execFileSync("lipo", ["-create", "-output", universalBin, arm64Bin, x64Bin], {
        stdio: "inherit",
      });
      chmodSync(universalBin, 0o755);
      console.log(`[sing-box] ready: ${universalBin}`);
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
