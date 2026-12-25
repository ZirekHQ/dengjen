// Package dengjen wraps libdengjen, the C API of the Dengjen text-to-speech engine.
package dengjen

/*
#cgo CFLAGS: -I${SRCDIR}/../../crates/frontends/capi
#cgo LDFLAGS: -L${SRCDIR}/../../target/release -llibdengjen
*/
import "C"
