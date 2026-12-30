// A plugin of the tests (go_plugins.rs): what the templates do not do with
// the Go kit. It writes what it was handed in its working folder.
package main

import (
	"errors"
	"fmt"
	"log"
	"os"
	"time"

	openrecord "github.com/BuuDevOff/OpenRecord/sdk/go"
)

func main() {
	fmt.Println("printed before Run")
	stream, err := os.Create("stream.bin")
	if err != nil {
		log.Fatal(err)
	}
	// Bytes a pipe in text mode would change.
	awkward := [...]byte{0x0A, 0x0D, 0x1A, 0x00, 0x0D, 0x0A, 0xFF, 0x1A}
	picture := openrecord.NewPicture(320, 180)
	for i := range picture.RGBA {
		picture.RGBA[i] = awkward[i%len(awkward)]
	}
	tone := make([]float32, 960*2)
	for i := range tone {
		tone[i] = float32(i%8) / 8
	}
	packets := 0

	err = openrecord.Run(openrecord.Plugin{
		ID:      "org.openrecord.example.go-everything",
		Version: "1.0.0",
		Settings: []openrecord.Setting{
			openrecord.Toggle{Key: "name", Label: openrecord.Label{"en": "Name", "fr": "Nom"}, Default: true},
			openrecord.Choice{
				Key:   "platform",
				Label: openrecord.Label{"en": "Platform"},
				Options: []openrecord.Option{
					{Value: "all", Label: openrecord.Label{"en": "All"}},
					{Value: "twitch", Label: openrecord.Label{"en": "Twitch"}},
				},
				Default: "all",
			},
		},
		Start: func(host *openrecord.Host) error {
			fmt.Println("printed in a handler")
			if err := host.Store("Not a key", ""); !errors.Is(err, openrecord.ErrInvalid) {
				return errors.New("a bad key was taken")
			}
			return host.Notify("Go is ready")
		},
		Draw: func(host *openrecord.Host, ask openrecord.Ask) (*openrecord.Picture, error) {
			if ask.Settings["platform"] == "twitch" {
				time.Sleep(200 * time.Millisecond) // Other events wait meanwhile.
				return openrecord.NewPicture(1, 1), host.Store("drawn-for", ask.Settings["platform"])
			}
			return picture, nil
		},
		Sound: func(*openrecord.Host, openrecord.SoundAsk) (openrecord.Sound, error) {
			return openrecord.Sound{SampleRate: 48_000, Channels: 2, Samples: tone}, nil
		},
		Viewers: func(host *openrecord.Host, platforms []openrecord.Audience) error {
			return host.Store("viewers", fmt.Sprint(platforms))
		},
		Packet: func(_ *openrecord.Host, packet *openrecord.Packet) error {
			packets++
			_, err := stream.Write(packet.Data)
			return err
		},
		StreamEnd: func(host *openrecord.Host) error {
			return host.Store("packets", fmt.Sprint(packets))
		},
		Stop: func(*openrecord.Host) {
			if err := os.WriteFile("stopped", []byte("in order"), 0o600); err != nil {
				log.Print(err)
			}
		},
	})
	if err != nil {
		log.Fatal(err)
	}
}
