# Extension strings and menu items through the resource lookup

Findings for [ticket 0054](../../issues/initial-research/0054-a-string-and-menu-item-provider-for-extensions.md),
2026-12-05. Marks: **V** verified by running or by reading the code, **I** inferred. The core that uses them is
rainbos-4g's [`core/core.c`](../../../rainbos-4g/core/core.c); its README describes the API.

## The lookup's exit (V)

`0x75584(context, type, id)` stores 0 at `sp + 4`, walks the chain of objects linked at `+0x10`, calls each one's
vtable word `+0x50` as `(object, type, id, sp + 4)`, and stops at the first that returns nonzero. At `0x755d8` it
loads the result and returns. Every lookup through `0x75584` passes `0x755d8`, whatever the context and chain, with
the type in `r5`, the ID in `r6` and the answer, or 0, at `sp + 4`. The core hooks `0x755d8` with `bl`; `lr` is
free there because the function pops `pc`.

## The four questions

1. **Where and when.** At `0x755d8`, from the first lookup, which comes before the parse driver; the core's hook
   is written with the rest of the core. Extensions register strings and menu items in `rainbos_init`, at the
   parse driver, and boot builds the menus after that, so the first lookup that needs them finds them (V: Album
   Artists' Music item and the hello item in the emulator; Album Artists' item on the player under its own hook
   before this change). A linked provider object was not built: each context has its own chain, and when Apple
   relinks them is unknown.
2. **IDs.** The core hands out `0x7a00` to `0x7aff`. Every `Str ` ID in the 19 resource files lies between
   `-0x153` and `0x4b8f` (V). Callers load a menu item's label with `ldrsh`, so IDs arrive sign-extended and must
   stay below `0x8000` (V: Shuffle, `-0x6b`, reached `0x755d8` as `0xffffff95`). No code immediate, literal pool,
   TCmd constant, `View` or `Menu` holds a value in `0x7900` to `0x7bff` (V). Apple also asks for IDs that nothing
   answers, all below `0x5600`, such as `0x300` to `0x30f`, `0x25ae` and `0x3590` to `0x359b`; the provider answers
   only its own block, so it never answers those.
3. **What resolves through it.** A menu item's label goes through `0x77750`, `0x77368` and `0x75584` (V). A screen
   title set with `0x1b848(controller, 0x261f, id, 0x80)` does too: Album Artists' title screen is unchanged with
   the core serving its string (V). A setting's label does, through the label view `0xcf744`, the row case at
   `0x7321c` and `0x77750` (V, traced on Shuffle). A setting's value text does, but its ID is chosen by code: the
   handler at `0x732d0` picks `0x27b6` for Off or `0x27b7` for Songs and looks it up from `0x73ddc` (V). A new
   setting's values therefore need code that picks an ID; the provider can serve the strings. The core's API 1.2
   does this with a value function ([Settings items](settings-items.md)). A list's row text
   does not resolve through it: rows are asked through the commander's `+0x68`
   ([apple-list-screens.md](apple-list-screens.md)).
4. **The `+0x50` hook.** An extension list's title needs no `+0x50` hook: name a registered string in `0x1b848`
   with provider `0x80`. Album Artists hooks neither vtable word. The core's list mode, when it is built, still
   needs `+0x68` for rows (I, from 3).

## The rest of the list

- **Other paths.** `0x72a88(type, id)` tail-calls `0x75584` when the current component's context, `[ctx + 0x30]`,
  is nonzero, and otherwise returns 0 without a walk (V). The component call at `0x33bf0` is `+0x48`, `0x39b2c` in
  all three chain classes: it posts a change event through `0xf2da0` and `0x39a84` and is not a lookup (V), so
  `0x419b` there is a change key, not a string ID.
- **Other languages.** With French chosen, IDs no file holds still reach `0x755d8` with 0 (V). Translated strings
  come from chain object `0x11f54f98`, whose `+0x50`, `0x72e84`, searches its file set at `+0x40` through `0x74504`
  and `0x75d98` (V); changing language swaps files in that set rather than relinking the chain (I). The e2e test's
  French run shows hello's item at the end of Musique.
- **Encoding.** `Str ` resources are zero-terminated UTF-8: French "Réglages" is stored `52 c3 a9 …`, and Japanese,
  Korean and Chinese are multi-byte (V). An extension's string is the same (I: ASCII drawn, accented text not yet
  drawn from an extension).

## Menus (V)

A `Menu` resource is a count and items of ten words. Word 5 holds a position code in its high half and the label's
ID in its low half; word 8 holds the label's ID again. All 25 menus number their codes from `0x307`, one per item,
up to `0x30f` in the largest. The core gives an added item the next code past the menu's highest. Hello's item in a
ten-item Music took `0x0310`, which no stock menu uses, and drew and ran.

The core builds an edited menu the first time Apple looks the menu up after the loader has finished, from the
stock answer, and answers with the
copy from then on. Building from the answer means a stock item an extension patched with `patch_word` before then
keeps the patch: the e2e test's `menu` run patches Composers and still chooses it with hello's item added.

## Overriding Apple's strings (not built)

The exit can override as well as add: at `0x755d8` the answer is in the slot, and a hook may replace it. Album
Artists did this for `Menu 0x25ee` before the core took the site (V). An earlier point exists, the entry at
`0x75584`, which could answer before the walk, but the core's hooks run the displaced instruction and continue, so
skipping the walk would need a new kind of hook, and it would save only the walk. Lookups that `0x72a88` ends
early never reach the exit, but they return nothing in stock either, so an override at the exit misses no string
Apple shows (I).
