<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay #439, PR #114 stale-row wording check, Chad

Reviewed `FilesErrStale` at `1f639582` (`userland/i18n-core/src/lib.rs:578-579`).

1. **PASS — English.** “That folder moved or was removed. Files opened the nearest folder above it.” reads naturally, states what happened, and uses the catalog terms `Files` and `folder`.
2. **PASS — Spanish.** “Esa carpeta se movió o se eliminó. Archivos abrió la carpeta más cercana por encima.” reads naturally, matches the English, and uses the catalog terms `Archivos` and `carpeta`.

The PM ruling is satisfied: the row describes the folder that Files already opened. No replacement is required.
