#define MOZ_UNIFIED_BUILD
#include "@SRC@/intl/components/src/RelativeTimeFormat.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/RelativeTimeFormat.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/RelativeTimeFormat.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/String.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/String.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/String.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/TimeZone.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/TimeZone.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/TimeZone.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
