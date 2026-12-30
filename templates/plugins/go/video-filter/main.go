// Example video filter plugin: the picture of a source in shades of gray.
//
// The user adds it to the filters of a source, in its settings on the
// Production tab. The next picture of a source comes once this one is given
// back: a filter that takes longer than a frame lasts gives fewer pictures a
// second.
//
// One plugin can filter several sources. This one remembers nothing from one
// picture to the next; one that does, a trail or an average, keeps it apart by
// frame.Instance and forgets it in FilterEnd.
//
// Permission in plugin.json: video-filter.
package main

import (
	"log"

	openrecord "github.com/BuuDevOff/OpenRecord/sdk/go"
)

func main() {
	err := openrecord.Run(openrecord.Plugin{
		ID:      "org.openrecord.example.go-grayscale",
		Version: "1.0.0",
		Filter: func(_ *openrecord.Host, frame *openrecord.Frame) error {
			for rgba := frame.RGBA; len(rgba) >= 4; rgba = rgba[4:] {
				gray := luma(rgba[0], rgba[1], rgba[2])
				rgba[0], rgba[1], rgba[2] = gray, gray, gray
			}
			return nil
		},
	})
	if err != nil {
		log.Fatal(err)
	}
}

// luma is the brightness of a colour, with the weights of BT.709 in 256ths.
func luma(red, green, blue uint8) uint8 {
	return uint8((54*uint32(red) + 183*uint32(green) + 19*uint32(blue)) / 256)
}
