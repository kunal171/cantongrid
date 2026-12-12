// Include the repository's terms even when the archive is installed on its own.
import { copyFileSync } from "node:fs";

for (const file of ["LICENSE", "NOTICE"]) {
  copyFileSync(new URL(`../../../${file}`, import.meta.url), new URL(`../${file}`, import.meta.url));
}
