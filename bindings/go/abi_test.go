package dengjen

import "testing"

// Package init succeeded only because the library ABI equals the header ABI.
func TestRule086_LibraryABIVersionEqualsHeaderAndIsOne(t *testing.T) {
	const want uint32 = 1
	if got := libraryABIVersion(); got != want {
		t.Errorf("libraryABIVersion() = %d, want %d", got, want)
	}
	if headerABIVersion != want {
		t.Errorf("headerABIVersion = %d, want %d", headerABIVersion, want)
	}
	if libraryABIVersion() != headerABIVersion {
		t.Errorf("library ABI %d differs from header ABI %d", libraryABIVersion(), headerABIVersion)
	}
}
