// Pins String.prototype.localeCompare order of ASCII for crates/zc-shared/src/gen_ui/contract.rs.
const chars: string[] = [];
for (let code = 0x20; code < 0x7f; code += 1) chars.push(String.fromCharCode(code));
chars.sort((a, b) => a.localeCompare(b));
console.log(JSON.stringify(chars.join("")));
const words = ["/p/b.html", "/p/a-b.html", "/p/a.html", "/p/A.html", "/p/a_b.html", "/P/a.html", "/p/ab.html", "/p/a1.html"];
console.log(JSON.stringify([...words].sort((a, b) => a.localeCompare(b))));
console.log(JSON.stringify(["a", "A", "b", "B", "ab", "aB", "Ab"].sort((a, b) => a.localeCompare(b))));
