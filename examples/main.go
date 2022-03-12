package main

import (
	np "github.com/aymanbagabas/nowplaying"
)

func main() {
	p := np.New()
	if p != nil {
		p.Play()
	}
}
