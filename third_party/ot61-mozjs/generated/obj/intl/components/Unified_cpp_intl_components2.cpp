#define MOZ_UNIFIED_BUILD
#include "@SRC@/intl/components/src/Locale.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/Locale.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/Locale.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/LocaleCanonicalizer.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/LocaleCanonicalizer.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/LocaleCanonicalizer.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/LocaleGenerated.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/LocaleGenerated.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/LocaleGenerated.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/MeasureUnit.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/MeasureUnit.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/MeasureUnit.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/NumberFormat.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/NumberFormat.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/NumberFormat.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/NumberFormatFields.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/NumberFormatFields.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/NumberFormatFields.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
