package winrt

// const void * winrt_getHandlerVtbl(void);
import "C"
import (
	"log"
	"unsafe"

	"github.com/go-ole/go-ole"
)

var (
	IID_IGlobalSystemMediaTransportControlsSessionManagerHandler                       = ole.NewGUID("10f0074e-923d-5510-8f4a-dde37754ca0e")
	IID_IAsyncOperationBooleanHandler                                                  = ole.NewGUID("c1d3d1a2-ae17-5a5f-b5a2-bdcc8844889a")
	IID_IAsyncOperationGlobalSystemMediaTransportControlsSessionMediaPropertiesHandler = ole.NewGUID("84593a3d-951a-55b6-8353-5205e577797b")
)

// Handler implements event handler interfaces (ITypedHandlerHandler). This is
// therefore a valid COM object, derived from IUnknown.
type Handler struct {
	ole.IUnknown
	IID    *ole.GUID
	Result *ole.IInspectable
	Status AsyncStatus
}

// NewHandler creates a new COM object for event callbacks. The IID must be the
// IID for a particular event, which is unfortunately not included in the *.idl
// files but has to be found in the relevant C++/WinRT header files.
func NewHandler(iid *ole.GUID) *Handler {
	// Another way to find the IID is to print the requested IID in the
	// QueryInterface method below. The first queried IID is likely the one
	// that is the event interface IID.

	// The event must be allocated on the C heap, because it is not allowed to
	// retain a pointer on the Go heap after a non-Go call returns (e.g.
	// syscall.Syscall).
	event := (*Handler)(C.malloc(C.size_t(unsafe.Sizeof(Handler{}))))
	event.RawVTable = (*interface{})(C.winrt_getHandlerVtbl())
	event.IID = iid
	return event
}

//export winrt_Handler_QueryInterface
func winrt_Handler_QueryInterface(handlerPtr, iidPtr unsafe.Pointer, ppvObject *unsafe.Pointer) uintptr {
	log.Print("winrt_Handler_QueryInterface")
	// This function must adhere to the QueryInterface defined here:
	// https://docs.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown
	iid := (*ole.GUID)(iidPtr)
	handler := (*Handler)(handlerPtr)
	if ole.IsEqualGUID(iid, handler.IID) {
		// This is us.
		*ppvObject = handlerPtr
		return ole.S_OK
	}
	if ole.IsEqualGUID(iid, ole.IID_IUnknown) {
		// This is our parent. There are some limitations as to what we can
		// return here, but returning the *Event pointer is fine.
		*ppvObject = handlerPtr
		return ole.S_OK
	}
	return ole.E_NOINTERFACE
}

// HRESULT (STDMETHODCALLTYPE* QueryInterface)(__FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
//     REFIID riid,
//     void** ppvObject);
// ULONG (STDMETHODCALLTYPE* AddRef)(__FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This);
// ULONG (STDMETHODCALLTYPE* Release)(__FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This);
// HRESULT (STDMETHODCALLTYPE* Invoke)(__FIAsyncOperationCompletedHandler_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* This,
//     __FIAsyncOperation_1_Windows__CMedia__CControl__CGlobalSystemMediaTransportControlsSessionManager* asyncInfo,
//     AsyncStatus asyncStatus);

//export winrt_Handler_Invoke
func winrt_Handler_Invoke(handlerPtr, infoPtr unsafe.Pointer, status AsyncStatus) uintptr {
	log.Print("winrt_Handler_Invoke")
	// See the quote above.
	handler := (*Handler)(handlerPtr)
	infoInspectable := (*ole.IInspectable)(infoPtr)
	handler.Result = infoInspectable
	handler.Status = status
	return ole.S_OK
}
