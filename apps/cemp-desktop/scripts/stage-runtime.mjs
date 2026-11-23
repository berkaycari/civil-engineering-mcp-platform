#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(__dirname, "..");
const repoRoot = path.resolve(desktopDir, "..", "..");
const stagedRoot = path.join(desktopDir, "src-tauri", "staged");
const stagedBinDir = path.join(stagedRoot, "bin");
const stagedWorkersDir = path.join(stagedRoot, "workers");

const isWin = process.platform === "win32";
const exeName = isWin ? "cemp-mcp.exe" : "cemp-mcp";
const stageTargetDir = process.env.CEMP_STAGE_TARGET_DIR
  ? path.resolve(repoRoot, process.env.CEMP_STAGE_TARGET_DIR)
  : path.join(repoRoot, "target", "dist-desktop-stage");

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function copyDirClean(src, dst, filterFn = () => true) {
  if (!fs.existsSync(src)) return false;
  fs.rmSync(dst, { recursive: true, force: true });
  ensureDir(dst);
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    if (!filterFn(entry.name)) continue;
    const s = path.join(src, entry.name);
    const d = path.join(dst, entry.name);
    if (entry.isDirectory()) {
      copyDirClean(s, d, filterFn);
    } else if (entry.isFile()) {
      fs.copyFileSync(s, d);
    }
  }
  return true;
}

if (process.env.CEMP_SKIP_STAGE !== "1") {
  console.log("[cemp-desktop] Staging cemp-mcp release binary...");
  execFileSync(
    "cargo",
    [
      "build",
      "--release",
      "--locked",
      "-p",
      "cemp-mcp",
      "--bin",
      "cemp-mcp",
      "--target-dir",
      stageTargetDir,
    ],
    { cwd: repoRoot, stdio: "inherit" }
  );

  const builtBin = path.join(stageTargetDir, "release", exeName);
  if (!fs.existsSync(builtBin)) {
    throw new Error(`Expected built cemp-mcp binary at ${builtBin}`);
  }

  ensureDir(stagedBinDir);
  const destBin = path.join(stagedBinDir, exeName);
  fs.copyFileSync(builtBin, destBin);
  if (!isWin) {
    fs.chmodSync(destBin, 0o755);
  }
  console.log(`[cemp-desktop] Staged binary -> ${destBin}`);

  // Exclude local staging, virtual environments, caches, and test fixtures.
  const filterSafe = (name) => !name.startsWith(".")
    && name !== "__pycache__"
    && name !== "tests"
    && !name.endsWith(".egg-info")
    && !name.endsWith(".pyc");

  copyDirClean(
    path.join(repoRoot, "workers", "python-runtime"),
    path.join(stagedWorkersDir, "python-runtime"),
    filterSafe
  );
  copyDirClean(
    path.join(repoRoot, "workers", "rfem-python"),
    path.join(stagedWorkersDir, "rfem-python"),
    filterSafe
  );

  // Stage Windows .NET workers built by the packaging script or release workflow.
  if (isWin) {
    const autocadCandidates = [
      path.join(repoRoot, "workers", "autocad-dotnet", "src", "Cemp.AutoCad.Worker", "bin", "Release", "net10.0"),
      path.join(repoRoot, "workers", "autocad-dotnet", "dist", "staging", "worker"),
    ];
    for (const cand of autocadCandidates) {
      if (fs.existsSync(path.join(cand, "Cemp.AutoCad.Worker.exe"))) {
        copyDirClean(cand, path.join(stagedWorkersDir, "autocad-worker"));
        console.log("[cemp-desktop] Staged AutoCAD .NET worker.");
        break;
      }
    }

    const sapCandidates = [
      path.join(repoRoot, "workers", "sap2000-dotnet", "src", "Cemp.Sap2000.Worker", "bin", "Release", "net10.0"),
      path.join(repoRoot, "bin", "sap2000-worker"),
    ];
    for (const cand of sapCandidates) {
      if (fs.existsSync(path.join(cand, "Cemp.Sap2000.Worker.exe"))) {
        copyDirClean(cand, path.join(stagedWorkersDir, "sap2000-worker"));
        console.log("[cemp-desktop] Staged SAP2000 .NET worker.");
        break;
      }
    }
  }
} else {
  console.log("[cemp-desktop] CEMP_SKIP_STAGE=1; skipping binary staging.");
}
