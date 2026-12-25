// Package dengjen wraps libdengjen, the C API of the Dengjen text-to-speech engine.
package dengjen

/*
#cgo CFLAGS: -I${SRCDIR}/../../crates/frontends/capi
#cgo LDFLAGS: -L${SRCDIR}/../../target/release -llibdengjen
#include "libdengjen.h"
*/
import "C"

// headerABIVersion is the ABI version of the libdengjen.h these bindings were compiled with.
const headerABIVersion uint32 = C.DENGJEN_ABI_VERSION

func libraryABIVersion() uint32 { return uint32(C.libdengjenAbiVersion()) }

// init refuses to run against a native library built for a different ABI than the header,
// instead of corrupting memory on the first call.
func init() {
	if libraryABIVersion() != headerABIVersion {
		panic("dengjen: the native library's ABI version differs from the header these bindings were built with; build both from the same release")
	}
}
