# The C runtime of the C code CMake builds for MSVC: libopus, the only one
# (ADR-0310). `.cargo/config.toml` names this file as the toolchain file.
#
# libopus picks its runtime from an option of its own, whatever flags the
# `cmake` crate gives. It must be the program's: inside it when Cargo builds
# with `crt-static`, as releases are (ADR-0325). Without this a release
# loads the Visual C++ runtime, which a clean Windows does not have.

if("$ENV{CARGO_CFG_TARGET_FEATURE}" MATCHES "crt-static")
  set(OPUS_STATIC_RUNTIME ON CACHE BOOL "The C runtime inside the program" FORCE)
endif()
