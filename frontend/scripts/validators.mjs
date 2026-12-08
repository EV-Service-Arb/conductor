// The answers' validators, compiled here rather than in the page: the pages run no eval (docs/spec/wallet.md).
import { readFileSync, writeFileSync } from "node:fs";

import { compileValidators } from "@evinvest/api/compile";

const read = (file) => JSON.parse(readFileSync(file, "utf8"));
writeFileSync("src/shared/api/validators.ts", compileValidators(read("src/shared/api/openapi.json"), { validateBrowserOut: "/components/schemas/BrowserOut" }));
for (const service of ["review_archive", "sites"])
  writeFileSync(`src/shared/api/services/${service}.validators.ts`, compileValidators(read(`src/shared/api/services/${service}.json`)));
