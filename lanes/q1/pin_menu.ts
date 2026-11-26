// Pins the desktop menu tables: SHA-256 over "locale\tid\tmessage\n" rows, locales in
// zh-CN / en-US / fa-IR order, ids in desktopMenuMessageIds order; plus format probes.
import { createHash } from "node:crypto";
import {
  desktopMenuMessageIds,
  desktopMenuMessages,
  formatDesktopMenuMessage,
} from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/desktopMenu.ts";

const locales = ["zh-CN", "en-US", "fa-IR"] as const;
const hash = createHash("sha256");
let rows = 0;
for (const locale of locales) {
  for (const id of Object.values(desktopMenuMessageIds)) {
    hash.update(`${locale}\t${id}\t${desktopMenuMessages[locale][id]}\n`);
    rows++;
  }
}
console.log("rows", rows, "ids", Object.keys(desktopMenuMessageIds).length);
console.log("sha256", hash.digest("hex"));
console.log(
  JSON.stringify(
    formatDesktopMenuMessage("en-US", "desktopMenu.help.downloadingUpdateProgress", {
      progress: 42.5,
    }),
  ),
);
console.log(
  JSON.stringify(
    formatDesktopMenuMessage("zh-CN", "titleBar.menu.app.quit", { appName: "Z", unused: 1 }),
  ),
);
