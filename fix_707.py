import pathlib

p = pathlib.Path("crates/estarus/src/agent/wire_anthropic.rs")
t = p.read_text(encoding="utf-8")

old = '        state.consume(r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"th:\\"a.md\\"}"}"#);'
new = '        state.consume(r##"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"th:\\"a.md\\""}"##);'
assert old in t, "linea 707"
t = t.replace(old, new, 1)
p.write_text(t, encoding="utf-8")
print("ok")
