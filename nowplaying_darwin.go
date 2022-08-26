package nowplaying

/*
   // Use export CGO_LDFLAGS_ALLOW=".*" to allow unknown flags

   #cgo darwin CFLAGS: -DDARWIN -x objective-c -fobjc-arc -I${SRCDIR}/include
   #cgo darwin LDFLAGS: -iframework /System/Library/PrivateFrameworks -lobjc -framework MediaRemote -framework Cocoa
   #include "nowplaying_darwin.h"
*/
import "C"
import (
	"time"
	"unsafe"
)

type nowplaying struct{}

func registerNowplaying() {
	C.registerNowplaying()
}

func nativeLoop() {
	C.nativeLoop()
}

func quit() {
	C.quit()
}

func IsPlaying() bool {
	is := bool(C.IsPlaying())
	return is
}

func GetMetadata() *Metadata {
	var m *C.struct_Metadata
	m = (*C.struct_Metadata)(C.malloc(C.sizeof_struct_Metadata))
	defer C.free(unsafe.Pointer(m))
	C.GetMetadata(m)
	et := float64(m.elapsedTime)
	metadata := &Metadata{
		Title:    C.GoString(m.title),
		Artist:   C.GoString(m.artist),
		Album:    C.GoString(m.album),
		Artwork:  C.GoBytes(unsafe.Pointer(m.albumArtwork), C.int(m.albumArtworkLength)),
		Duration: float64(m.duration),
	}
	metadata.Position = position(IsPlaying(), et, int64(m.timestamp))
	return metadata
}

func PlayPause() {
	C.PlayPause()
}

func Play() {
	C.Play()
}

func Pause() {
	C.Pause()
}

func Stop() {
	// MacOS does have a stop command, but it's not working
	// so we'll just pause and set the position to 0
	// C.Stop()
	Pause()
	SetPosition(0)
}

func Next() {
	C.Next()
}

func Previous() {
	C.Previous()
}

func position(is bool, pos float64, ts int64) float64 {
	if is {
		t := time.Unix(ts, 0)
		ets := time.Since(t).Seconds()
		return ets + pos
	}
	return pos
}

func Position() float64 {
	return GetMetadata().Position
}

func SetPosition(position float64) {
	C.SetElapsedTime(C.double(position))
}

func Seek(offset float64) {
	pos := Position()
	SetPosition(pos + offset)
}

//export onInfoChange
func onInfoChange() {
	OnInfoChange()
}

//export onPlayerChange
func onPlayerChange() {
	OnPlayerChange()
}

//export onStatusChange
func onStatusChange() {
	OnStatusChange()
}

//export nowplaying_ready
func nowplaying_ready() {
	nowplayingReady()
}

//export nowplaying_on_exit
func nowplaying_on_exit() {
	nowplayingExit()
}
