# JavaScript and TypeScript plugins

`openrecord.d.ts` describes everything Open Record offers to a script. Copy it
next to your code: your editor and TypeScript read it. There is nothing to
install, and nothing else to put in the package.

```js
import { definePlugin } from "openrecord";

export default definePlugin({
  draw() {
    return new Date().toLocaleTimeString();
  },
});
```

With TypeScript, use `"lib": ["ES2023"]` and no `DOM`: a script has no browser
objects. The package holds the JavaScript.

The guide is [`docs/guide/plugin-sdk.md`](../../docs/guide/plugin-sdk.md).
