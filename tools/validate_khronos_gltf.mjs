#!/usr/bin/env node
// Validate GLB assets with the official Khronos glTF Validator 2.0
// (`gltf-validator`, the same library behind https://github.khronos.org/glTF-Validator/).
//
// The validator is a Node package rather than a repo dependency, so install it
// on demand and point this script at it:
//
//   npm install --no-save gltf-validator
//   node tools/validate_khronos_gltf.mjs assets/characters/auntie_mei/auntie_mei.glb
//
// A directory argument expands to `<dir>/<id>/<id>.glb`. Exit status is
// non-zero when any asset reports validation errors.

import { readFileSync, readdirSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(import.meta.url);

function loadValidator() {
  const bases = [
    process.env.GLTF_VALIDATOR_HOME,
    path.join(process.cwd(), "node_modules"),
    process.cwd(),
  ].filter(Boolean);
  for (const base of bases) {
    try {
      return require(path.join(base, "gltf-validator"));
    } catch {
      /* try next candidate */
    }
  }
  try {
    return require("gltf-validator");
  } catch {
    return null;
  }
}

const validator = loadValidator();
if (!validator) {
  console.error(
    "gltf-validator is not installed.\n" +
      "  npm install --no-save gltf-validator\n" +
      "  GLTF_VALIDATOR_HOME=/path/to/node_modules node tools/validate_khronos_gltf.mjs <file-or-dir>..."
  );
  process.exit(2);
}

function collect(args) {
  const files = [];
  for (const arg of args) {
    if (!statSync(arg).isDirectory()) {
      files.push(arg);
      continue;
    }
    for (const name of readdirSync(arg).sort()) {
      const sub = path.join(arg, name);
      if (!statSync(sub).isDirectory()) continue;
      const candidate = path.join(sub, `${name}.glb`);
      try {
        if (statSync(candidate).isFile()) files.push(candidate);
      } catch {
        /* not a character folder */
      }
    }
  }
  return files;
}

const args = process.argv.slice(2).filter((a) => !a.startsWith("-"));
const files = args.length ? collect(args) : collect(["assets/characters"]);
if (!files.length) {
  console.error("no GLB files found");
  process.exit(1);
}

console.log(`Khronos glTF Validator ${validator.version()}`);

let failures = 0;
for (const file of files) {
  const bytes = new Uint8Array(readFileSync(file));
  // The validator API is async; top-level await keeps the loop sequential.
  const report = await validator.validateBytes(bytes, {
    uri: path.basename(file),
    maxIssues: 50,
    severityOverrides: {},
  });
  const { numErrors, numWarnings, numInfos, numHints } = report.issues;
  const status = numErrors === 0 ? "PASS" : "FAIL";
  if (numErrors !== 0) failures += 1;
  console.log(
    `[${status}] ${file}  errors=${numErrors} warnings=${numWarnings} ` +
      `infos=${numInfos} hints=${numHints}`
  );
  for (const issue of report.issues.messages) {
    if (issue.severity === 0) continue; // hints are noise for our pipeline
    const sev = ["ERROR", "WARN ", "INFO "][issue.severity] ?? "?????";
    console.log(`        ${sev} ${issue.code} @ ${issue.pointer}: ${issue.message}`);
  }
}

console.log(`\n${files.length} GLB checked, ${failures} failed`);
process.exit(failures ? 1 : 0);
