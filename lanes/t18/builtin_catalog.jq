# Lane t18 run 20: the original's provider catalog without the providers of Chinese vendors (the
# plan the owner approved on 2026-11-24: their presets are not ported).
# Works on the text, not on the parsed value: `jq .` writes the original's short lists over
# several lines, and every byte that stays is to stay as it is. An entry of the catalog's lists
# opens with "{" and closes with "}" at eight blanks. An entry goes when
#   - it is a template whose base address belongs to one of the vendors, or
#   - it names the id of such a template (the templates stand first in the file), or
#   - it is a site rule whose address pattern names one of the vendors' hosts.
# Rules that match a model's name alone stay: they serve every other host of the same model.
# Run (repository root; the original's file is outside of the repository):
#   jq -Rnrf lanes/t18/builtin_catalog.jq ../Source_Examples/ZCodium/config/provider/zcode-builtin.json
# It prints the text of crates/polybius/src/zcode_builtin.json. The coordinator places the result
# there: a lane writes no generated file into crates/.
def vendor_address:
  gsub("\\\\"; "")
  | test("https://([a-z0-9-]+[.])*(z[.]ai|bigmodel[.]cn|moonshot[.]cn|minimaxi[.]com|deepseek[.]com|aliyuncs[.]com|xiaomimimo[.]com)([^a-z0-9.-]|$)");

reduce inputs as $line (
  {out: [], entry: null, gone: []};
  if $line == "        {" then .entry = [$line]
  elif .entry != null then
    .entry += [$line]
    | if $line | test("^        },?$") then
        (.entry | join("\n") | rtrimstr(",") | fromjson) as $value
        | if (($value.config.api.baseUrl? // "") | vendor_address) then
            .gone += [$value.templateId]
          elif (.gone | index($value.templateId // "")) != null
            or (($value.baseUrlMatch // "") | vendor_address) then .
          else .out += .entry
          end
        | .entry = null
      else . end
  else
    (if ($line | test("^      ]")) and .out[-1] == "        }," then .out[-1] = "        }" else . end)
    | .out += [$line]
  end
)
| .out[]
