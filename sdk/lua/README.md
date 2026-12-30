# Lua plugins

`openrecord.lua` describes everything Open Record offers to a script, for
editors with the [Lua language server](https://luals.github.io). Copy it next
to your code. There is nothing to install, it is never run, and the package
does not need it.

```lua
---@type openrecord.Plugin
return {
  draw = function(host, ask)
    return os.date("%H:%M:%S")
  end,
}
```

Scripts run in Lua 5.4. The guide is
[`docs/guide/plugin-sdk.md`](../../docs/guide/plugin-sdk.md).
