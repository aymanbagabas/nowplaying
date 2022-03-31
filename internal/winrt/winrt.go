package winrt

import "github.com/go-ole/go-ole"

// printGUIDs prints the GUIDs this IInspectable implements. It is primarily
// intended for debugging.
func printGUIDs(inspectable *ole.IInspectable) {
	guids, err := inspectable.GetIids()
	if err != nil {
		println("could not get GUIDs for IInspectable:", err.Error())
		return
	}
	for _, guid := range guids {
		println("guid:", guid.String())
	}
}

// makeError makes a *ole.OleError if hr is non-nil. If it is nil, it will
// return nil.
// This is an utility function to easily convert an HRESULT into a Go error
// value.
func makeError(hr uintptr) error {
	if hr != 0 {
		return ole.NewError(hr)
	}
	return nil
}

// mustSucceed can be called to check the return value of getters, which should
// always succeed. If hr is non-zero, it will panic with an error message.
func mustSucceed(hr uintptr) {
	if hr != 0 {
		// Status is a getter, so should never return an error unless
		// an invalid `v` is passed in (for example, `v` is nil) - in
		// which case, there is definitely a bug and we should fail
		// early.
		panic("winbt: unexpected error: " + ole.NewError(hr).String())
	}
}
