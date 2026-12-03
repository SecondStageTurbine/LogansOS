// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// OT-61 S1b: the one piece of libc++abi's stdlib_typeinfo.cpp neo-crt needs
// (third_party/ot61-crt/vendor/libcxxabi/src/stdlib_typeinfo.cpp, llvmorg-18.1.8,
// same licence). std::type_info's destructor is its key function, so this file,
// built with -frtti, emits type_info's vtable and type_info, which libc++abi's
// __class_type_info family (private_typeinfo.cpp) derives from. bad_cast and
// bad_typeid are left out: exceptions are off (__cxa_bad_cast and
// __cxa_bad_typeid abort, src/lib.rs), and their typeinfo would need
// std::exception's, which libc++ here is built without.
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM
// Exceptions. See https://llvm.org/LICENSE.txt for license information.

#include <typeinfo>

namespace std {

type_info::~type_info() {}

} // namespace std
