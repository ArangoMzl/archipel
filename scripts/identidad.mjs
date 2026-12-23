// Cambia la identidad de Muelle por la de Archipel en todo lo que ven Windows o el usuario.
// Se puede repetir: vuelve a ejecutarlo después de integrar una versión de Muelle.
//   node scripts/identidad.mjs          aplica los cambios (después: cargo fmt --all)
//   node scripts/identidad.mjs --check  falla si queda algo por cambiar
// No toca los nombres internos: crates `muelle-*`, comentarios, ids `muelle:*` guardados en la configuración.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const check = process.argv.includes("--check");
const REPO = "https://github.com/ArangoMzl/archipel";
const archivos = execFileSync("git", ["ls-files"], { encoding: "utf8" }).split("\n").filter(Boolean);

/** Nombres de archivos y direcciones, válidos en cualquier tipo de archivo. */
const comun = (t) =>
  t
    .replaceAll("https://github.com/crafter-station/Muelle", REPO)
    .replaceAll("https://raw.githubusercontent.com/crafter-station/Muelle/main", "https://raw.githubusercontent.com/ArangoMzl/archipel/main")
    .replaceAll("https://muelle.crafter.run/privacy", `${REPO}#privacy`)
    .replaceAll("CrafterStation.Muelle", "Arkevo.Archipel")
    .replaceAll("app.muelle.settings", "pro.arkevo.archipel.settings")
    .replace(/\bmuelle-settings\.exe\b/gi, "archipel-settings.exe")
    .replace(/\bmuelle\.exe\b/gi, "archipel.exe")
    .replace(/\bmuelle\.log\b/g, "archipel.log")
    .replace(/\bmuelle_hook(?=\.|")/g, "archipel_hook")
    .replace(/\bbak-muelle\b/g, "bak-archipel");
/** El aviso de copyright de Muelle se conserva: lo pide su licencia MIT. */
/** La marca, sola o como prefijo de una clase o un mensaje de Windows. */
const marca = (t) => t.replace(/(?<![A-Za-z_])Muelle(?=[A-Z][a-z]|\b)(?! contributors)/g, "Archipel");

/** Solo dentro de textos entre comillas; los comentarios y el código no cambian. */
const rust = (t) =>
  t
    .split("\n")
    .map((l) => {
      if (/^\s*\/\//.test(l)) return l;
      if (/^\s*<(Author|Description)>/.test(l)) return marca(l);
      return l.replace(/"(?:[^"\\]|\\.)*"/g, (s) =>
        marca(comun(s)).replace("\\program files\\muelle\\", "\\program files\\archipel\\").replace('"InternalName", "muelle"', '"InternalName", "archipel"').replace('"--claude-hook"', '"--archipel-claude-hook"'));
    })
    .join("\n");
const todo = (t) => marca(comun(t));
/** Los nombres propios de NSIS (`$MuelleDockStopped`, `MuellePrivacyPage`) se conservan. */
const nsis = (t) => comun(t).replace(/(?<![\w$])Muelle\b/g, "Archipel");

const guiones = (t) =>
  nsis(t)
    .replaceAll("muelle-$triple.exe", "archipel-$triple.exe")
    .replaceAll("Get-Process muelle ", "Get-Process archipel ")
    .replaceAll("'MuelleWindow'", "'ArchipelWindow'");

const reglas = [
  [/^(crates|spikes|apps\/dock|apps\/settings\/src-tauri)\/.*\.rs$/, rust],
  [/^apps\/settings\/src-tauri\/tauri(\.bundle)?\.conf\.json$/, (t) => todo(t).replace('"binaries/muelle"', '"binaries/archipel"')],
  [/^apps\/settings\/src\/i18n\/.*\.json$/, todo],
  [/^apps\/settings\/(src\/.*\.tsx|index\.html)$/, (t) => t.replace(/>Muelle</g, ">Archipel<")],
  [/^apps\/settings\/src-tauri\/installer\//, nsis],
  [/^scripts\/(build-installer|measure|Test-TaskbarRestore|Test-InstallerPrivacy)\.ps1$/, guiones],
];

let cambiados = 0;
for (const archivo of archivos) {
  const regla = reglas.find(([patron]) => patron.test(archivo));
  if (!regla) continue;
  const antes = readFileSync(archivo, "utf8"), despues = regla[1](antes);
  if (antes === despues) continue;
  cambiados++;
  if (check) console.log(`pendiente: ${archivo}`);
  else writeFileSync(archivo, despues);
}
console.log(check ? `${cambiados} archivos con identidad heredada` : `${cambiados} archivos cambiados`);
process.exitCode = check && cambiados ? 1 : 0;
