#define MOZ_UNIFIED_BUILD
#include "@SRC@/intl/components/src/Bidi.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/Bidi.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/Bidi.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/BidiEmbeddingLevel.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/BidiEmbeddingLevel.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/BidiEmbeddingLevel.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/Calendar.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/Calendar.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/Calendar.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/Currency.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/Currency.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/Currency.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/DateIntervalFormat.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/DateIntervalFormat.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/DateIntervalFormat.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/DateTimeFormat.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/DateTimeFormat.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/DateTimeFormat.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
