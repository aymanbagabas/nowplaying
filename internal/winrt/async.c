// Unfortunately, this cannot be done entirely in pure go, for two reasons:
//   * An Async object must be shared with the C world (WinRT) after
//     syscall.Syscall returns. This is not allowed in Go, to keep the option
//     open to switch to a moving GC in the future. For this, it is needed to
//     allocate the Async object on the C heap (using malloc).
//   * Building a virtual function table is very difficult (if not impossible)
//     in pure Go. It might be possible using reflect, but due the the previous
//     issue I haven't investigated that.

#include <stdio.h>
#include <stdint.h>

#define E_NOTIMPL 0x80004001

// Note: these functions have a different signature but because they are only
// used as function pointers (and never called) and because they use C name
// mangling, the signature doesn't really matter.
void winrt_Async_QueryInterface(void);
void winrt_Async_put_Completed(void);
void winrt_Async_get_Completed(void);
void winrt_Async_GetResults(void);

// This is the contract the functions below should adhere to:
// https://docs.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown

static uint64_t winrt_Async_AddRef(void) {
	printf("winrt_Async_AddRef\n");
	// This is safe, see winrt_Async_Release.
	return 2;
}

static uint64_t winrt_Async_Release(void) {
	printf("winrt_Async_Release\n");
	// Pretend there is one reference left.
	// The docs say:
	// > This value is intended to be used only for test purposes.
	// Also see:
	// https://docs.microsoft.com/en-us/archive/msdn-magazine/2013/august/windows-with-c-the-windows-runtime-application-model
	return 1;
}

static uint64_t winrt_Async_GetIids(void) {
	printf("winrt_Async_GetIids\n");
	return E_NOTIMPL;
}

static uint64_t winrt_Async_GetRuntimeClassName(void) {
	printf("winrt_Async_GetRuntimeClassName\n");
	return E_NOTIMPL;
}

static uint64_t winrt_Async_GetTrustLevel(void) {
	printf("winrt_Async_GetTrustLevel\n");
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
	void *put_Completed;
	void *get_Completed;
	void *GetResults;
} AsyncVtbl_t;

    // HRESULT (STDMETHODCALLTYPE* GetIids)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
    //     ULONG* iidCount,
    //     IID** iids);
    // HRESULT (STDMETHODCALLTYPE* GetRuntimeClassName)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
    //     HSTRING* className);
    // HRESULT (STDMETHODCALLTYPE* GetTrustLevel)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
    //     TrustLevel* trustLevel);
    // HRESULT (STDMETHODCALLTYPE* put_Completed)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
    //     __FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* handler);
    // HRESULT (STDMETHODCALLTYPE* get_Completed)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
    //     __FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager** result);
    // HRESULT (STDMETHODCALLTYPE* GetResults)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
    //     __x_ABI_CWindows_CMedia_CControl_CIGlobalSystemMediaTransportControlsSessionManager** result);
// The Vtable itself. It can be kept constant.
static const AsyncVtbl_t winrt_AsyncVtbl = {
	(void*)winrt_Async_QueryInterface,
	(void*)winrt_Async_AddRef,
	(void*)winrt_Async_Release,
	(void*)winrt_Async_GetIids,
	(void*)winrt_Async_GetRuntimeClassName,
	(void*)winrt_Async_GetTrustLevel,
	(void*)winrt_Async_put_Completed,
	(void*)winrt_Async_get_Completed,
	(void*)winrt_Async_GetResults,
};

// A small helper function to get the Vtable.
const AsyncVtbl_t *winrt_getAsyncVtbl(void) {
	return &winrt_AsyncVtbl;
}