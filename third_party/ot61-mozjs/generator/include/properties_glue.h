/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef js_properties_glue_h
#define js_properties_glue_h

/* Generated with cbindgen:0.29.4 */

/* DO NOT MODIFY THIS MANUALLY! This file was generated using cbindgen. */

#include <cstdarg>
#include <cstdint>
#include <cstdlib>
#include <ostream>
#include <new>

extern "C" {

bool mozilla_properties_glue_add_property_ranges(void *list,
                                                 void *zone,
                                                 const char *name,
                                                 bool negate,
                                                 bool needs_case_folding);

}  // extern "C"

#endif  // js_properties_glue_h
