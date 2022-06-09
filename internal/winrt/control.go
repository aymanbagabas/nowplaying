package winrt

// const void * winrt_getControlVtbl(void);
import "C"
import (
	"log"
	"syscall"
	"unsafe"

	"github.com/go-ole/go-ole"
)

var (
	IID_IGlobalSystemMediaTransportControlsSession               = ole.NewGUID("7148C835-9B14-5AE2-AB85-DC9B1C14E1A8")
	IID_IGlobalSystemMediaTransportControlsSessionPlaybackInfo   = ole.NewGUID("94B4B6CF-E8BA-51AD-87A7-C10ADE106127")
	IID_IGlobalSystemMediaTransportControlsSessionManagerStatics = ole.NewGUID("2050C4EE-11A0-57DE-AED7-C97C70338245")
	// user32DLL                                                  = windows.NewLazyDLL("user32.dll")
	// procWinMediaControl                                        = user32DLL.NewProc("Windows.Media.Control.GlobalSystemMediaTransportControlsSession")
)

/*
[contract(Windows.Foundation.UniversalApiContract, 7.0)]
[exclusiveto(Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager)]
[uuid(CACE8EAC-E86E-504A-AB31-5FF8FF1BCE49)]
interface IGlobalSystemMediaTransportControlsSessionManager : IInspectable
{
	HRESULT GetCurrentSession([out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSession** result);
	HRESULT GetSessions([out] [retval] Windows.Foundation.Collections.IVectorView<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*>** result);
	[eventadd] HRESULT CurrentSessionChanged([in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager*, Windows.Media.Control.CurrentSessionChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token);
	[eventremove] HRESULT CurrentSessionChanged([in] EventRegistrationToken token);
	[eventadd] HRESULT SessionsChanged([in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager*, Windows.Media.Control.SessionsChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token);
	[eventremove] HRESULT SessionsChanged([in] EventRegistrationToken token);
}
*/
type IGlobalSystemMediaTransportControlsSessionManager struct {
	ole.IInspectable
}

type IGlobalSystemMediaTransportControlsSessionManagerVtbl struct {
	ole.IInspectableVtbl
	GetCurrentSession uintptr // HRESULT GetCurrentSession([out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSession** result);
}

func (v *IGlobalSystemMediaTransportControlsSessionManager) VTable() *IGlobalSystemMediaTransportControlsSessionManagerVtbl {
	return (*IGlobalSystemMediaTransportControlsSessionManagerVtbl)(unsafe.Pointer(v.RawVTable))
}

func (v *IGlobalSystemMediaTransportControlsSessionManager) GetCurrentSession() (session *IGlobalSystemMediaTransportControlsSession) {
	hr, _, _ := syscall.Syscall(
		v.VTable().GetCurrentSession,
		2,
		uintptr(unsafe.Pointer(v)),
		uintptr(unsafe.Pointer(&session)),
		0,
	)
	mustSucceed(hr)
	return
}

func GlobalSystemMediaTransportControlsSessionManager() (*IGlobalSystemMediaTransportControlsSessionManagerStatics, error) {
	inspectable, err := ole.RoGetActivationFactory("Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager", ole.IID_IInspectable)
	if err != nil {
		return nil, err
	}
	man := inspectable.MustQueryInterface(IID_IGlobalSystemMediaTransportControlsSessionManagerStatics)
	man.RawVTable = (*interface{})(C.winrt_getControlVtbl())
	return (*IGlobalSystemMediaTransportControlsSessionManagerStatics)(unsafe.Pointer(man)), nil
}

/*
[contract(Windows.Foundation.UniversalApiContract, 7.0)]
[exclusiveto(Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager)]
[uuid(2050C4EE-11A0-57DE-AED7-C97C70338245)]
interface IGlobalSystemMediaTransportControlsSessionManagerStatics : IInspectable
{
	HRESULT RequestAsync([out] [retval] Windows.Foundation.IAsyncOperation<Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager*>** operation);
}
*/
type IGlobalSystemMediaTransportControlsSessionManagerStatics struct {
	ole.IInspectable
	IID   *ole.GUID
	Async *Async
}

type IGlobalSystemMediaTransportControlsSessionManagerStaticsVtbl struct {
	ole.IInspectableVtbl
	QueryInterface      uintptr
	AddRef              uintptr
	Release             uintptr
	GetIids             uintptr
	GetRuntimeClassName uintptr
	GetTrustLevel       uintptr
	RequestAsync        uintptr // HRESULT RequestAsync([out] [retval] Windows.Foundation.IAsyncOperation<Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager*>** operation);
}

func (v *IGlobalSystemMediaTransportControlsSessionManagerStatics) VTable() *IGlobalSystemMediaTransportControlsSessionManagerStaticsVtbl {
	return (*IGlobalSystemMediaTransportControlsSessionManagerStaticsVtbl)(unsafe.Pointer(v.RawVTable))
}

//export winrt_Control_QueryInterface
func winrt_Control_QueryInterface(asyncPtr, iidPtr unsafe.Pointer, ppvObject *unsafe.Pointer) uintptr {
	log.Print("winrt_Control_QueryInterface")
	// This function must adhere to the QueryInterface defined here:
	// https://docs.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown
	iid := (*ole.GUID)(iidPtr)
	async := (*IGlobalSystemMediaTransportControlsSessionManagerStatics)(asyncPtr)
	async.IID = IID_IGlobalSystemMediaTransportControlsSessionManagerStatics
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

//export winrt_Control_RequestAsync
func winrt_Control_RequestAsync(manPtr unsafe.Pointer, operationPtr *unsafe.Pointer) uintptr {
	log.Printf("winrt_Control_RequestAsync")
	v := (*IGlobalSystemMediaTransportControlsSessionManagerStatics)(manPtr)
	async := (*Async)(*operationPtr)
	v.Async = async
	return ole.S_OK
}

func (v *IGlobalSystemMediaTransportControlsSessionManagerStatics) RequestAsync() *Async {
	async := NewAsync(IID_IAsyncOperationGlobalSystemMediaTransportControlsSessionManager)
	hr, _, err := syscall.Syscall(
		v.VTable().RequestAsync,
		2,
		uintptr(unsafe.Pointer(v)),
		uintptr(unsafe.Pointer(&async)),
		0,
	)
	log.Printf("err: %v", err.Error())
	mustSucceed(hr)
	return async
}

/*
[contract(Windows.Foundation.UniversalApiContract, 7.0)]
[exclusiveto(Windows.Media.Control.GlobalSystemMediaTransportControlsSession)]
[uuid(7148C835-9B14-5AE2-AB85-DC9B1C14E1A8)]
interface IGlobalSystemMediaTransportControlsSession : IInspectable
{
	[propget] HRESULT SourceAppUserModelId([out] [retval] HSTRING* value);
	HRESULT TryGetMediaPropertiesAsync([out] [retval] Windows.Foundation.IAsyncOperation<Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties*>** operation);
	HRESULT GetTimelineProperties([out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionTimelineProperties** result);
	HRESULT GetPlaybackInfo([out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackInfo** result);
	HRESULT TryPlayAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryPauseAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryStopAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryRecordAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryFastForwardAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryRewindAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TrySkipNextAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TrySkipPreviousAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryChangeChannelUpAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryChangeChannelDownAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryTogglePlayPauseAsync([out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryChangeAutoRepeatModeAsync([in] Windows.Media.MediaPlaybackAutoRepeatMode requestedAutoRepeatMode, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryChangePlaybackRateAsync([in] DOUBLE requestedPlaybackRate, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryChangeShuffleActiveAsync([in] boolean requestedShuffleState, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	HRESULT TryChangePlaybackPositionAsync([in] INT64 requestedPlaybackPosition, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation);
	[eventadd] HRESULT TimelinePropertiesChanged([in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*, Windows.Media.Control.TimelinePropertiesChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token);
	[eventremove] HRESULT TimelinePropertiesChanged([in] EventRegistrationToken token);
	[eventadd] HRESULT PlaybackInfoChanged([in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*, Windows.Media.Control.PlaybackInfoChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token);
	[eventremove] HRESULT PlaybackInfoChanged([in] EventRegistrationToken token);
	[eventadd] HRESULT MediaPropertiesChanged([in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*, Windows.Media.Control.MediaPropertiesChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token);
	[eventremove] HRESULT MediaPropertiesChanged([in] EventRegistrationToken token);
}
*/
type IGlobalSystemMediaTransportControlsSession struct {
	ole.IInspectable
}
type IGlobalSystemMediaTransportControlsSessionVtbl struct {
	ole.IInspectableVtbl
	SourceAppUserModelId            uintptr // [out] [retval] HSTRING* value
	TryGetMediaPropertiesAsync      uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties*>** operation
	GetTimelineProperties           uintptr // [out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionTimelineProperties** result
	GetPlaybackInfo                 uintptr // [out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackInfo** result
	TryPlayAsync                    uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryPauseAsync                   uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryStopAsync                    uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryRecordAsync                  uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryFastForwardAsync             uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryRewindAsync                  uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TrySkipNextAsync                uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TrySkipPreviousAsync            uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryChangeChannelUpAsync         uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryChangeChannelDownAsync       uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryTogglePlayPauseAsync         uintptr // [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryChangeAutoRepeatModeAsync    uintptr // [in] Windows.Media.MediaPlaybackAutoRepeatMode requestedAutoRepeatMode, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryChangePlaybackRateAsync      uintptr // [in] DOUBLE requestedPlaybackRate, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryChangeShuffleActiveAsync     uintptr // [in] boolean requestedShuffleState, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	TryChangePlaybackPositionAsync  uintptr // [in] INT64 requestedPlaybackPosition, [out] [retval] Windows.Foundation.IAsyncOperation<boolean>** operation
	AddTimelinePropertiesChanged    uintptr // [in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*, Windows.Media.Control.TimelinePropertiesChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token
	RemoveTimelinePropertiesChanged uintptr // [in] EventRegistrationToken token
	AddPlaybackInfoChanged          uintptr // [in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*, Windows.Media.Control.PlaybackInfoChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token
	RemovePlaybackInfoChanged       uintptr // [in] EventRegistrationToken token
	AddMediaPropertiesChanged       uintptr // [in] Windows.Foundation.TypedEventHandler<Windows.Media.Control.GlobalSystemMediaTransportControlsSession*, Windows.Media.Control.MediaPropertiesChangedEventArgs*>* handler, [out] [retval] EventRegistrationToken* token
	RemoveMediaPropertiesChanged    uintptr // [in] EventRegistrationToken token
}

func (v *IGlobalSystemMediaTransportControlsSession) VTable() *IGlobalSystemMediaTransportControlsSessionVtbl {
	return (*IGlobalSystemMediaTransportControlsSessionVtbl)(unsafe.Pointer(v.RawVTable))
}

// func NewGlobalSystemMediaTransportControlsSession() (*IGlobalSystemMediaTransportControlsSession, error) {
// 	inspectable, err := ole.RoGetActivationFactory("Windows.Media.Control.GlobalSystemMediaTransportControlsSession", ole.IID_IInspectable)
// 	if err != nil {
// 		return nil, err
// 	}
// 	session := inspectable.MustQueryInterface(IID_IGlobalSystemMediaTransportControlsSession)
// 	return (*IGlobalSystemMediaTransportControlsSession)(unsafe.Pointer(session)), nil
// }

// func (v *IGlobalSystemMediaTransportControlsSession) TryGetMediaPropertiesAsync() error {
// 	hr, _, _ := syscall.Syscall(
// 		v.VTable().TryGetMediaPropertiesAsync,
// 		1,
// 		uintptr(unsafe.Pointer(v)),
// 		0,
// 		0)
// 	return makeError(hr)
// }

/*
[contract(Windows.Foundation.UniversalApiContract, 7.0)]
[exclusiveto(Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackInfo)]
[uuid(94B4B6CF-E8BA-51AD-87A7-C10ADE106127)]
interface IGlobalSystemMediaTransportControlsSessionPlaybackInfo : IInspectable
{
	[propget] HRESULT Controls([out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackControls** value);
	[propget] HRESULT PlaybackStatus([out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus* value);
	[propget] HRESULT PlaybackType([out] [retval] Windows.Foundation.IReference<Windows.Media.MediaPlaybackType>** value);
	[propget] HRESULT AutoRepeatMode([out] [retval] Windows.Foundation.IReference<Windows.Media.MediaPlaybackAutoRepeatMode>** value);
	[propget] HRESULT PlaybackRate([out] [retval] Windows.Foundation.IReference<DOUBLE>** value);
	[propget] HRESULT IsShuffleActive([out] [retval] Windows.Foundation.IReference<boolean>** value);
}
*/
type IGlobalSystemMediaTransportControlsSessionPlaybackInfo struct {
	ole.IInspectable
}

type IGlobalSystemMediaTransportControlsSessionPlaybackInfoVtbl struct {
	ole.IInspectableVtbl
	Controls        uintptr // [out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackControls** value;
	PlaybackStatus  uintptr // [out] [retval] Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus* value;
	PlaybackType    uintptr // [out] [retval] Windows.Foundation.IReference<Windows.Media.MediaPlaybackType>** value;
	AutoRepeatMode  uintptr // [out] [retval] Windows.Foundation.IReference<Windows.Media.MediaPlaybackAutoRepeatMode>** value;
	PlaybackRate    uintptr // [out] [retval] Windows.Foundation.IReference<DOUBLE>** value;
	IsShuffleActive uintptr // [out] [retval] Windows.Foundation.IReference<boolean>** value;
}

func (v *IGlobalSystemMediaTransportControlsSessionPlaybackInfo) VTable() *IGlobalSystemMediaTransportControlsSessionPlaybackInfoVtbl {
	return (*IGlobalSystemMediaTransportControlsSessionPlaybackInfoVtbl)(unsafe.Pointer(v.RawVTable))
}

type GlobalSystemMediaTransportControlsSessionPlaybackStatus uint32

const (
	GlobalSystemMediaTransportControlsSessionPlaybackStatus_Closed GlobalSystemMediaTransportControlsSessionPlaybackStatus = iota
	GlobalSystemMediaTransportControlsSessionPlaybackStatus_Opened
	GlobalSystemMediaTransportControlsSessionPlaybackStatus_Changing
	GlobalSystemMediaTransportControlsSessionPlaybackStatus_Stopped
	GlobalSystemMediaTransportControlsSessionPlaybackStatus_Playing
	GlobalSystemMediaTransportControlsSessionPlaybackStatus_Paused
)

func (v *IGlobalSystemMediaTransportControlsSessionPlaybackInfo) PlaybackStatus() (status GlobalSystemMediaTransportControlsSessionPlaybackStatus) {
	hr, _, _ := syscall.Syscall(
		v.VTable().PlaybackStatus,
		2,
		uintptr(unsafe.Pointer(v)),
		uintptr(unsafe.Pointer(&status)),
		0,
	)
	mustSucceed(hr)
	return status
}

func (v *IGlobalSystemMediaTransportControlsSession) GetPlaybackInfo() (info *IGlobalSystemMediaTransportControlsSessionPlaybackInfo) {
	hr, _, _ := syscall.Syscall(
		v.VTable().GetPlaybackInfo,
		2,
		uintptr(unsafe.Pointer(v)),
		uintptr(unsafe.Pointer(&info)),
		0,
	)
	mustSucceed(hr)
	return
}
