// Compile the AssemblyScript plugins into dist/<name>-as/ bundles, next to
// the rust ones from build-plugins.sh.
import asc from "assemblyscript/asc";
import { copyFile, mkdir, readdir } from "node:fs/promises";
import { basename, join } from "node:path";

const src = "plugins/as/assembly";
const out = process.env.DIST ?? "dist";
const notPlugins = new Set(["abi.ts"]);

const files = (await readdir(src)).filter((f) => f.endsWith(".ts") && !notPlugins.has(f));
for (const file of files) {
  const name = basename(file, ".ts");
  const dir = join(out, `${name}-as`);
  await mkdir(dir, { recursive: true });
  const { error, stderr } = await asc.main([
    join(src, file),
    "--outFile", join(dir, `${name}-as.wasm`),
    "--optimize",
    "--noAssert",
    // one-shot plugins, nothing worth freeing
    "--runtime", "stub",
    // no env.abort import: an abort just traps
    "--use", "abort=",
  ]);
  if (error) {
    console.error(stderr.toString());
    process.exit(1);
  }
  await copyFile(join("plugins/as", `${name}.toml`), join(dir, "plugin.toml"));
}
console.log(`built ${files.length} assemblyscript plugin(s) into ${out}/`);
