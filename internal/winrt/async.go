package winrt

// const void * winrt_getAsyncVtbl(void);
import "C"
import (
	"log"
	"unsafe"

	"github.com/go-ole/go-ole"
)

// enum class AsyncStatus {
//   Started = 0,
//   Completed,
//   Canceled,
//   Error,
// };
type AsyncStatus int32

const (
	AsyncStatus_Started AsyncStatus = iota
	AsyncStatus_Completed
	AsyncStatus_Canceled
	AsyncStatus_Error
)

var (
	IID_IAsyncOperationGlobalSystemMediaTransportControlsSessionManager         = ole.NewGUID("3eec115e-7346-5c27-8c5f-da78514a277b")
	IID_IAsyncOperationBoolean                                                  = ole.NewGUID("cdb5efb3-5788-509d-9be1-71ccb8a3362a")
	IID_IAsyncOperationGlobalSystemMediaTransportControlsSessionMediaProperties = ole.NewGUID("b185e6f3-e0d8-51cb-913f-c98d48c93c46")
)

type Async struct {
	ole.IUnknown
	IID     *ole.GUID
	Handler *Handler
	Result  *ole.IInspectable
}

func NewAsync(iid *ole.GUID, handler *Handler) *Async {
	async := (*Async)(C.malloc(C.size_t(unsafe.Sizeof(Async{}))))
	async.RawVTable = (*interface{})(C.winrt_getAsyncVtbl())
	async.IID = iid
	async.Handler = handler
	return async
}

//export winrt_Async_QueryInterface
func winrt_Async_QueryInterface(asyncPtr, iidPtr unsafe.Pointer, ppvObject *unsafe.Pointer) uintptr {
	log.Print("winrt_Async_QueryInterface")
	// This function must adhere to the QueryInterface defined here:
	// https://docs.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown
	iid := (*ole.GUID)(iidPtr)
	async := (*Async)(asyncPtr)
	if ole.IsEqualGUID(iid, async.IID) {
		// This is us.
		*ppvObject = asyncPtr
		return ole.S_OK
	}
	if ole.IsEqualGUID(iid, ole.IID_IUnknown) {
		// This is our parent. There are some limitations as to what we can
		// return here, but returning the *Event pointer is fine.
		*ppvObject = asyncPtr
		return ole.S_OK
	}
	return ole.E_NOINTERFACE
}

// HRESULT (STDMETHODCALLTYPE* put_Completed)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
//     __FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* handler);
// HRESULT (STDMETHODCALLTYPE* get_Completed)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
//     __FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager** result);
// HRESULT (STDMETHODCALLTYPE* GetResults)(__FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
//     __x_ABI_CWindows_CMedia_CControl_CIGlobalSystemMediaTransportControlsSessionManager** result);

//export winrt_Async_put_Completed
func winrt_Async_put_Completed(asyncPtr, handlerPtr unsafe.Pointer) uintptr {
	log.Print("winrt_Async_put_Completed")
	async := (*Async)(asyncPtr)
	handler := (*Handler)(handlerPtr)
	async.Handler = handler
	return ole.S_OK
}

//export winrt_Async_get_Completed
func winrt_Async_get_Completed(asyncPtr unsafe.Pointer, handlerPtr uintptr) uintptr {
	log.Print("winrt_Async_get_Completed")
	async := (*Async)(asyncPtr)
	async.Handler = (*Handler)(unsafe.Pointer(handlerPtr))
	return ole.S_OK
}

//export winrt_Async_GetResults
func winrt_Async_GetResults(asyncPtr unsafe.Pointer, resultPtr uintptr) uintptr {
	log.Print("winrt_Async_GetResults")
	async := (*Async)(asyncPtr)
	result := (*ole.IInspectable)(unsafe.Pointer(resultPtr))
	async.Result = result
	return ole.S_OK
}
