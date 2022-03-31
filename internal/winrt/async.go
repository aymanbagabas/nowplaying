package winrt

// const void * winrt_getAsyncVtbl(void);
import "C"
import (
	"unsafe"

	"github.com/go-ole/go-ole"
)

var (
	IID_IAsyncOperationGlobalSystemMediaTransportControlsSessionManager         = ole.NewGUID("3eec115e-7346-5c27-8c5f-da78514a277b")
	IID_IAsyncOperationGlobalSystemMediaTransportControlsSessionMediaProperties = ole.NewGUID("b185e6f3-e0d8-51cb-913f-c98d48c93c46")
	IID_IAsyncOperationBoolean                                                  = ole.NewGUID("cdb5efb3-5788-509d-9be1-71ccb8a3362a")
)

type Async struct {
	ole.IUnknown
	IID     *ole.GUID
	Handler func(*Async, *ole.IInspectable)
}

func NewAsync(iid *ole.GUID, handler func(*Async, *ole.IInspectable)) *Async {
	async := (*Async)(C.malloc(C.size_t(unsafe.Sizeof(Async{}))))
	async.RawVTable = (*interface{})(C.winrt_getAsyncVtbl())
	async.IID = iid
	async.Handler = handler
	return async
}

func winrt_Async_QueryInterface(asyncPtr, iidPtr unsafe.Pointer, ppvObject *unsafe.Pointer) uintptr {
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
	return 0x80004002 // E_NOTINTERFACE
}
