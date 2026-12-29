# Ifá-Lang for VS Code

The official VS Code extension for **Ifá-Lang** - the Yoruba programming language.

## Features

- 🌈 **Syntax Highlighting** - Colors for Odù domains, keywords, strings
- 💡 **Intellisense** - Autocomplete for all 16 Odù domains + `Coop`
- 🐛 **Debugging** - Babalawo debugger with breakpoints (DAP, see `package.json` `debuggers`)
- ⚡ **Diagnostics** - Real-time error checking

## Quick Start

1. Install the extension
2. Open any `.ifa` file
3. Start coding!

```ifa
ìbà Irosu;
Irosu.fo("Hello, World!");
àṣẹ;
```

## Dual Syntax Support

Ifá-Lang supports both **Yoruba** and **English** keywords:

| Yoruba | English | Purpose |
|--------|---------|---------|
| `ìbà` | `import` | Import module |
| `ayanmọ` | `let` | Variable |
| `ese` | `fn` | Function |
| `ti` | `if` | Conditional |
| `àṣẹ` | `end` | End program |

## The 16 Odù Domains + Coop

| Domain | Purpose |
|--------|---------|
| Ogbe | System |
| Oyeku | Exit/Sleep |
| Iwori | Time |
| Odi | Files |
| Irosu | Output |
| Owonrin | Random |
| Obara | Math+ |
| Okanran | Errors |
| Ogunda | Arrays |
| Osa | Concurrency |
| Ika | Strings |
| Oturupon | Math- |
| Otura | Network |
| Irete | Crypto |
| Ose | Graphics |
| Ofun | Permissions |
| **Coop** | FFI bridge (Domain 16) |

`Opele` is reserved for the 240 derived Odù and has no method surface yet.

## Requirements

- Node.js 16+ and npm (the extension is TypeScript — see `tsconfig.json`)
- Ifá-Lang CLI on your `PATH`: [github.com/AAEO04/ifa_lang](https://github.com/AAEO04/ifa_lang)

## Links

- [Documentation](https://github.com/AAEO04/ifa_lang/tree/main/docs) — site source, rendered at `docs/index.html`
- [The Book](https://github.com/AAEO04/ifa_lang/blob/main/docs/book/index.html) — five volumes, every example verified in CI
- [Examples](https://github.com/AAEO04/ifa_lang/tree/main/tests/book_examples) — executable fixtures with real `ifa run` output

---

**Àṣẹ!** *(It is done!)*
