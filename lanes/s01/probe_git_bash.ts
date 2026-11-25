import {
  gitBashPathToWindowsPath,
  windowsPathToGitBashPath,
} from "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src/path/git-bash.ts";

const toWin = ["C:", "c:\\", "Z:\\a b\\c", "1:\\a", "", "plain\\path", "C:\\repo\\sub", "C:repo\\sub", "\\\\server\\share"];
for (const input of toWin) console.log("toBash", JSON.stringify(input), JSON.stringify(windowsPathToGitBashPath(input)));
const toBashInputs = [
  "/c", "/c/", "/cygdrive/e", "/cygdrive/e/", "/cygdrive/e//x", "/cd/x", "/cygdrive/ee/x", "/", "", "rel/dir",
  "/c/repo/sub", "/cygdrive/d/repo", "//server/share/repo", "/c\n", "/cygdrive/e\n", "/x//y",
];
for (const input of toBashInputs) console.log("toWin", JSON.stringify(input), JSON.stringify(gitBashPathToWindowsPath(input)));
