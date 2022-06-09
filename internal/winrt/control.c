#include <stdio.h>
#include <stdint.h>

#define E_NOTIMPL 0x80004001

// Note: these functions have a different signature but because they are only
// used as function pointers (and never called) and because they use C name
// mangling, the signature doesn't really matter.
void winrt_Control_QueryInterface(void);
void winrt_Control_RequestAsync(void);

// This is the contract the functions below should adhere to:
// https://docs.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown

static uint64_t winrt_Control_AddRef(void) {
	printf("winrt_Control_AddRef\n");
	// This is safe, see winrt_Control_Release.
	return 2;
}

static uint64_t winrt_Control_Release(void) {
	printf("winrt_Control_Release\n");
	// Pretend there is one reference left.
	// The docs say:
	// > This value is intended to be used only for test purposes.
	// Also see:
	// https://docs.microsoft.com/en-us/archive/msdn-magazine/2013/august/windows-with-c-the-windows-runtime-application-model
	return 1;
}

static uint64_t winrt_Control_GetIids(void) {
	printf("winrt_Control_GetIids\n");
	return E_NOTIMPL;
}

static uint64_t winrt_Control_GetRuntimeClassName(void) {
	printf("winrt_Control_GetRuntimeClassName\n");
	return E_NOTIMPL;
}

static uint64_t winrt_Control_GetTrustLevel(void) {
	printf("winrt_Control_GetTrustLevel\n");
	return E_NOTIMPL;
}

// The Vtable structure for WinRT event interfaces.
typedef struct {
	void *QueryInterface;
	void *AddRef;
	void *Release;
	void *GetIids;
	void *GetRuntimeClassName;
	void *GetTrustLevel;
	void *RequestAsync;
} ControlVtbl_t;

// The Vtable itself. It can be kept constant.
static const ControlVtbl_t winrt_ControlVtbl = {
	(void*)winrt_Control_QueryInterface,
	(void*)winrt_Control_AddRef,
	(void*)winrt_Control_Release,
	(void*)winrt_Control_GetIids,
	(void*)winrt_Control_GetRuntimeClassName,
	(void*)winrt_Control_GetTrustLevel,
	(void*)winrt_Control_RequestAsync,
};

// A small helper function to get the Vtable.
const ControlVtbl_t * winrt_getControlVtbl(void) {
	return &winrt_ControlVtbl;
}