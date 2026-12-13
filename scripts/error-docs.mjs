// Writes the error list in docs/TROUBLESHOOTING.md from knowledge/errors.json: node scripts/error-docs.mjs
import fs from "node:fs"
const at = (p) => new URL(`../${p}`, import.meta.url)
const data = JSON.parse(fs.readFileSync(at("knowledge/errors.json"), "utf8"))
const errors = Array.isArray(data) ? data : data.errors
const hex = (n) => (n >= 0 && n < 256 ? String(n) : "0x" + (n >>> 0).toString(16).toUpperCase().padStart(8, "0"))
const list = errors.map((e) => {
  const seen = [...(e.exit ?? []).map((x) => `exit code \`${hex(x)}\``), ...(e.log ?? []).map((x) => `\`${x}\` in the log`), ...(e.crash ?? []).map((x) => `\`${x}\` in crashes.log`)]
  const source = e.source.startsWith("http") ? `[Source](${e.source})` : `Source: ${e.source}`
  return `### ${e.id}: ${e.title}\n\n${e.meaning}\n\n${seen.length ? `Recognised by ${seen.join(", ")}.\n\n` : ""}${e.fixes.map((f, i) => `${i + 1}. ${f}`).join("\n")}\n\n${source}\n`
})
const file = at("docs/TROUBLESHOOTING.md")
const [start, end] = ["<!-- errors:start -->", "<!-- errors:end -->"]
const text = fs.readFileSync(file, "utf8")
fs.writeFileSync(file, `${text.slice(0, text.indexOf(start) + start.length)}\n\n${list.join("\n")}\n${text.slice(text.indexOf(end))}`)
console.log(`${errors.length} errors written`)
