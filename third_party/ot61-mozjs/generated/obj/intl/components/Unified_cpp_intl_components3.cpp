#define MOZ_UNIFIED_BUILD
#include "@SRC@/intl/components/src/NumberFormatterSkeleton.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/NumberFormatterSkeleton.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/NumberFormatterSkeleton.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/NumberParser.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/NumberParser.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/NumberParser.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/NumberRangeFormat.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/NumberRangeFormat.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/NumberRangeFormat.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/NumberingSystem.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/NumberingSystem.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/NumberingSystem.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/PluralRules.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/PluralRules.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/PluralRules.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/Region.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/Region.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/Region.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
