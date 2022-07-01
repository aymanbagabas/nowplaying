package main

import (
	"errors"
	"fmt"
	"os"
	"strings"

	np "github.com/aymanbagabas/nowplaying"
	"github.com/spf13/cobra"
)

var (
	n       = np.New()
	rootCmd = &cobra.Command{
		Use:  "npctl [command]",
		Long: "npctl is a command line interface for controlling Now Playing player",
		Args: cobra.MinimumNArgs(1),
	}
	playPauseCmd = &cobra.Command{
		Use:     "play-pause",
		Aliases: []string{"toggle-play-pause"},
		Short:   "Toggle play/pause",
		Args:    cobra.NoArgs,
		Run: func(cmd *cobra.Command, args []string) {
			n.PlayPause()
		},
	}
	playCmd = &cobra.Command{
		Use:   "play",
		Short: "Play",
		Args:  cobra.NoArgs,
		Run: func(cmd *cobra.Command, args []string) {
			n.Play()
		},
	}
	pauseCmd = &cobra.Command{
		Use:   "pause",
		Short: "Pause",
		Args:  cobra.NoArgs,
		Run: func(cmd *cobra.Command, args []string) {
			n.Pause()
		},
	}
	stopCmd = &cobra.Command{
		Use:   "stop",
		Short: "Stop",
		Args:  cobra.NoArgs,
		Run: func(cmd *cobra.Command, args []string) {
			n.Stop()
		},
	}
	nextCmd = &cobra.Command{
		Use:   "next",
		Short: "Next",
		Args:  cobra.NoArgs,
		Run: func(cmd *cobra.Command, args []string) {
			n.Next()
		},
	}
	previousCmd = &cobra.Command{
		Use:     "previous",
		Short:   "Previous",
		Args:    cobra.NoArgs,
		Aliases: []string{"prev"},
		Run: func(cmd *cobra.Command, args []string) {
			n.Previous()
		},
	}
	positionCmd = &cobra.Command{
		Use:     "position",
		Short:   "Set position",
		Aliases: []string{"pos"},
		Args:    cobra.ExactArgs(1),
		Run: func(cmd *cobra.Command, args []string) {

		},
	}
	metadataCmd = &cobra.Command{
		Use:     "metadata",
		Short:   "Get metadata",
		Aliases: []string{"meta"},
		Args:    cobra.RangeArgs(0, 1),
		RunE: func(cmd *cobra.Command, args []string) error {
			var s strings.Builder
			is := n.IsPlaying()
			m := n.GetMetadata()
			pr := func(s string) error {
				switch s {
				case "title":
					fmt.Println(m.Title)
				case "artist":
					fmt.Println(m.Artist)
				case "album":
					fmt.Println(m.Album)
				case "artwork":
					fmt.Print(string(m.Artwork))
				case "duration":
					fmt.Println(m.Duration)
				case "position":
					fmt.Println(m.Position)
				case "is-playing":
					fmt.Println(is)
				default:
					return errors.New("invalid argument")
				}
				return nil
			}
			if len(args) > 0 {
				return pr(args[0])
			}
			if is {
				s.WriteString("Playing ")
			}
			if m.Title != "" {
				s.WriteString(m.Title)
			}
			if m.Artist != "" {
				s.WriteString(" by " + m.Artist)
			}
			if m.Album != "" {
				s.WriteString(" from " + m.Album)
			}
			if m.Duration > 0 && m.Position > 0 {
				dm := m.Duration / 60
				ds := int(m.Duration) % 60
				pm := m.Position / 60
				ps := int(m.Position) % 60
				s.WriteString(fmt.Sprintf(" (%.f:%02d/%.f:%02d)", pm, ps, dm, ds))
			}
			fmt.Println(s.String())
			return nil
		},
	}
)

func init() {
	rootCmd.AddCommand(
		playPauseCmd,
		playCmd,
		pauseCmd,
		stopCmd,
		nextCmd,
		previousCmd,
		positionCmd,
		metadataCmd,
	)
}

func main() {
	go n.Start()
	defer n.Close()
	if err := rootCmd.Execute(); err != nil {
		os.Exit(1)
	}
}
