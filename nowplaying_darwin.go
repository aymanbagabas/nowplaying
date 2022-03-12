package nowplaying

import (
	/*
	   #cgo darwin CFLAGS: -DDARWIN -x objective-c -fobjc-arc
	   #cgo darwin LDFLAGS: -L${SRCDIR} -framework Cocoa
	   #include <stdbool.h>
	   #include "nowplaying.h"
	*/
	"C"
)

func registerSystray() {
	C.registerNowplaying()
}

func nativeLoop() {
	C.nativeLoop()
}

func nativeEnd() {
	C.nativeEnd()
}

func nativeStart() {
	C.nativeStart()
}

func quit() {
	C.quit()
}
