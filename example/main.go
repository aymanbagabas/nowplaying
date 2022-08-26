package main

import (
	"fmt"

	now "github.com/aymanbagabas/nowplaying"
)

func main() {
	now.Run(func() {
		is := now.IsPlaying()
		fmt.Printf("Is Playing: %v\n", is)
		m := now.GetMetadata()
		fmt.Printf("%s %f/%f\n", m.Title, m.Position, m.Duration)
		now.Quit()
	}, func() {
		fmt.Println("Byee!!")
	})
}
