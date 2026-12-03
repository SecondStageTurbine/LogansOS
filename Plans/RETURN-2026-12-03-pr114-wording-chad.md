<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 436 — Chad's English and Spanish wording review of F1a (#114)

**Dispatch:** `Plans/DISPATCH-2026-12-03-relays-435-436-pr114.md`, Section 436.
**Reviewed head:** `d2ee3f843`, `claude/f1a-files-core`.
**RETURN branch:** `codex/pr114-wording-chad`.
**Verdict: FAIL.** The catalog is concise overall, but four error/refusal rows need clearer,
more natural wording before merge. The requested replacements are below.

## Wording review

1. **FAIL — English.** `userland/i18n-core/src/lib.rs:578-579` says “This is the nearest one
   above it,” which is vague and does not tell the person what to do. Use: “That folder moved or
   was removed. Open the nearest folder above it.” `:591-592` says “The system needs that item,
   so it stays,” which is opaque; use: “That item is in use by the system, so it can't be
   changed.” `:610` is less natural than the rest of the catalog; use: “No app can open this.”
   `:599-600` should identify the app naturally; use: “The Files app can't read its folders right
   now.”

2. **FAIL — Spanish.** `userland/i18n-core/src/lib.rs:578-579` should say
   “Esa carpeta se movió o se eliminó. Abre la carpeta más cercana por encima.” rather than
   “Esta es la más cercana por encima,” which is vague and omits the action. `:591-592` should
   say “Ese elemento está en uso por el sistema, así que no se puede cambiar.” rather than
   “El sistema necesita ese elemento, así que se queda,” which is not idiomatic and does not say
   what cannot be done. `:599-600` should say “La app Archivos no puede leer sus carpetas ahora.”
   rather than “Archivos no puede leer sus carpetas ahora.” `:610` should say “Ninguna app puede
   abrir esto.” rather than “Ninguna app abre esto.”

3. **PASS — Plurals and numbers.** `userland/i18n-core/src/lib.rs:545-552` has the required
   `1 item`/`2 items` and `1 elemento`/`2 elementos` forms, and the decimal-mark row at `:549`
   produces `1.5 KB` in English and `1,5 KB` in Spanish. `:557-558` gives the natural base
   names `New folder` and `Carpeta nueva`, so generated numbered names read naturally as
   `New folder 2` and `Carpeta nueva 2`.

4. **FAIL — Delete question and refusals.** `:565-569` and `:581-582` are clear about deletion
   and the non-empty-folder refusal, and `:604-607` clearly says that an oversized copy leaves
   nothing copied. However, the no-app refusal at `:610` is awkward in both languages and should
   use the replacements in items 1 and 2; the busy refusal at `:591-592` also needs the same
   replacement to explain why the operation was not done.

5. **PASS — Terms.** The catalog consistently uses `Files`, `folder`/`carpeta`, `file`/`archivo`,
   `rename`/`cambiar el nombre`, `delete`/`eliminar`, `copy`/`copiar`, `paste`/`pegar`, and
   `open`/`abrir`, matching the surrounding Home/editor/Settings vocabulary. The proposed
   changes preserve those terms.

## Requested change list

- `userland/i18n-core/src/lib.rs:578-579`: replace both stale-folder rows with the wording above.
- `userland/i18n-core/src/lib.rs:591-592`: replace both busy-item rows with the wording above.
- `userland/i18n-core/src/lib.rs:599-600`: replace both root-unavailable rows with the wording
  above.
- `userland/i18n-core/src/lib.rs:610`: replace both no-app rows with the wording above.
