"N\t" + (.name // ""),
(["exports","imports"][] as $k
  | .[$k] // empty
  | if type == "object" and (keys | all(startswith(".") or startswith("#")))
    then to_entries[]
    else {key: ".", value: .}
    end
  | .key as $key
  | .value
  | if type == "string"
    then "E\t\($key)\t-\t\(.)"
    else paths(strings) as $p
      | "E\t\($key)\t\($p | map(tostring) | join("."))\t\(getpath($p))"
    end),
(["main","module","types","source"][] as $m | .[$m] // empty | "M\t\($m)\t\(.)")
