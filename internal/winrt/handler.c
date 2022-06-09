#include <stdio.h>
#include <stdint.h>

// Note: these functions have a different signature but because they are only
// used as function pointers (and never called) and because they use C name
// mangling, the signature doesn't really matter.
void winrt_Handler_Invoke(void);
void winrt_Handler_QueryInterface(void);

// This is the contract the functions below should adhere to:
// https://docs.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown

static uint64_t winrt_Handler_AddRef(void) {
	printf("winrt_Handler_AddRef\n");
	// This is safe, see winrt_Handler_Release.
	return 2;
}

static uint64_t winrt_Handler_Release(void) {
	printf("winrt_Handler_Release\n");
	// Pretend there is one reference left.
	// The docs say:
	// > This value is intended to be used only for test purposes.
	// Also see:
	// https://docs.microsoft.com/en-us/archive/msdn-magazine/2013/august/windows-with-c-the-windows-runtime-application-model
	return 1;
}

// The Vtable structure for WinRT event interfaces.
typedef struct {
	void *QueryInterface;
	void *AddRef;
	void *Release;
	void *Invoke;
} HandlerVtbl_t;

// The Vtable itself. It can be kept constant.
static const HandlerVtbl_t winrt_HandlerVtbl = {
	(void*)winrt_Handler_QueryInterface,
	(void*)winrt_Handler_AddRef,
	(void*)winrt_Handler_Release,
	(void*)winrt_Handler_Invoke,
};

// A small helper function to get the Vtable.
const HandlerVtbl_t * winrt_getHandlerVtbl(void) {
	return &winrt_HandlerVtbl;
}