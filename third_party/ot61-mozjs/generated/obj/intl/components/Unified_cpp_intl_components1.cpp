#define MOZ_UNIFIED_BUILD
#include "@SRC@/intl/components/src/DateTimeFormatUtils.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/DateTimeFormatUtils.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/DateTimeFormatUtils.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/DateTimePatternGenerator.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/DateTimePatternGenerator.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/DateTimePatternGenerator.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/DisplayNames.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/DisplayNames.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/DisplayNames.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/ICU4CGlue.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/ICU4CGlue.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/ICU4CGlue.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/ICU4CLibrary.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/ICU4CLibrary.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/ICU4CLibrary.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
#include "@SRC@/intl/components/src/ListFormat.cpp"
#ifdef PL_ARENA_CONST_ALIGN_MASK
#error "@SRC@/intl/components/src/ListFormat.cpp uses PL_ARENA_CONST_ALIGN_MASK, so it cannot be built in unified mode."
#undef PL_ARENA_CONST_ALIGN_MASK
#endif
#ifdef INITGUID
#error "@SRC@/intl/components/src/ListFormat.cpp defines INITGUID, so it cannot be built in unified mode."
#undef INITGUID
#endif
