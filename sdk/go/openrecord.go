// Package openrecord is the kit for Open Record plugins written in Go.
//
// A plugin is a program of its own that Open Record starts and talks to on
// its standard input and output (protocol 1). The kit speaks that protocol:
// a plugin fills in a [Plugin] with the handlers it needs and gives it to
// [Run].
//
//	package main
//
//	import (
//		"log"
//
//		openrecord "github.com/BuuDevOff/OpenRecord/sdk/go"
//	)
//
//	func main() {
//		err := openrecord.Run(openrecord.Plugin{
//			ID:      "org.example.hello",
//			Version: "1.0.0",
//			Start: func(host *openrecord.Host) error {
//				return host.ShowText("Hello")
//			},
//		})
//		if err != nil {
//			log.Fatal(err)
//		}
//	}
//
// # Handlers
//
// Handlers run one at a time, in the order Open Record asked, so what they
// share needs no lock. Heartbeats are answered meanwhile, but a picture, a
// block of sound or a filtered picture not given back within 2 seconds stops
// the plugin: longer work belongs in a goroutine of the plugin's own. A
// [Host] may be used from any goroutine.
//
// A [Block], a [Frame] and a [Packet], and what they hold, are used again for
// the next call. A handler that keeps one makes a copy.
//
// An error a handler returns is written to the log, at most once a second,
// and the plugin goes on: Open Record is answered with the sound or the
// picture as it stands, no new picture, or silence. Two things end the
// plugin with an error, and Open Record then starts it again: an error from
// Start, and a panic.
//
// # Printing
//
// Standard output carries the protocol. The kit takes it for itself when the
// program starts and points [os.Stdout] at standard error, so a forgotten
// fmt.Println breaks nothing. Open Record drops standard error: use
// [Host.Log] for what should be read in its developer mode.
package openrecord

import (
	"errors"
	"fmt"
	"io"
	"os"
	"sync/atomic"
	"time"
)

// Plugin is what a plugin is and does. ID and Version are needed and are the
// ones of plugin.json; every handler may be left out.
type Plugin struct {
	// ID is the identifier in plugin.json, such as "org.example.hello".
	ID string
	// Version is the plugin_version in plugin.json, such as "1.0.0".
	Version string
	// Settings are what the user can set on each source that shows the
	// plugin. They come back with each [Ask]. Needs the video-source
	// permission and host API 0.1.3.
	Settings []Setting

	// Start is called once, before every other handler.
	Start func(host *Host) error
	// Tick is called about once a second. Ticks that come while another
	// handler works are made one.
	Tick func(host *Host) error
	// Draw gives the picture asked for, or nil when it did not change. It is
	// not called while a text is shown with [Host.ShowText]. The picture may
	// be the same one, drawn over, each time. Needs video-source.
	Draw func(host *Host, ask Ask) (*Picture, error)
	// PictureEnd says that no source shows this picture any more: what is
	// kept for [Ask.Picture] can go.
	PictureEnd func(host *Host, picture uint32)
	// Audio changes the samples of a block in place, within the 10 ms it
	// lasts. Needs audio-effect.
	Audio func(host *Host, block *Block) error
	// AudioEnd says that a place of the mixer is gone: what is kept for
	// [Block.Instance] can go.
	AudioEnd func(host *Host, instance uint32)
	// Sound gives the next milliseconds of the plugin's own sound. Needs
	// audio-source.
	Sound func(host *Host, ask SoundAsk) (Sound, error)
	// Filter changes the pixels of a source's picture in place, without
	// changing its size. Needs video-filter.
	Filter func(host *Host, frame *Frame) error
	// FilterEnd says that a source is not filtered any more: what is kept
	// for [Frame.Instance] can go.
	FilterEnd func(host *Host, instance uint32)
	// Viewers says how many people watch the user's streams, once that is
	// known and then when it changes. Needs read-viewers.
	Viewers func(host *Host, platforms []Audience) error
	// StreamStart says that a stream starts: its packets follow. Needs
	// stream-output.
	StreamStart func(host *Host, stream Stream) error
	// Packet hands over one encoded packet of the stream. It does not wait
	// for a network: once 256 packets or 16 MiB wait for it the kit reads
	// nothing more, heartbeats included, until it took some. That tells Open
	// Record to leave pictures out, but a handler stuck for 2 seconds then
	// stops the plugin.
	Packet func(host *Host, packet *Packet) error
	// StreamEnd says that the stream ended.
	StreamEnd func(host *Host) error
	// Spectrum is what was heard of a sound asked for with [Host.Listen]. One
	// that waits gives way to the next of the same sound. Needs
	// audio-analysis.
	Spectrum func(host *Host, heard *Heard) error
	// NowPlaying is what the computer plays, when it changes; nil when nothing
	// plays. art is the picture of the album, PNG or JPEG; empty without one,
	// or when it is the one given last. Needs media-session.
	NowPlaying func(host *Host, playing *Playing, art []byte) error
	// Inputs is what the user did, in order, of the kinds asked for with
	// [Host.WatchInputs]. at is on the clock of [Ask.Time]. Needs input-events.
	Inputs func(host *Host, at time.Duration, inputs []Input) error
	// InputsPaused says that no input is told until it is called again with
	// false: every key shown is let go of.
	InputsPaused func(host *Host, paused bool)
	// Action is the action the user asked for, by its [Action.ID]. Needs
	// hotkeys.
	Action func(host *Host, id string) error
	// Scenes is the scene on air, empty when there is none, and the names of
	// all of them: first, then when it changes. Needs read-scenes.
	Scenes func(host *Host, active string, names []string) error
	// Stop is called last, when Open Record stops the plugin or closes. It
	// has about a tenth of a second, and can ask Open Record nothing more.
	// It is not called after a panic, nor while another handler still works.
	Stop func(host *Host)
}

// Ask is a picture Open Record asks for.
type Ask struct {
	// Picture numbers the picture. Each set of settings the user made has
	// one of its own; 0 is the one of a source where nothing was set.
	Picture uint32
	// Time is what the picture is drawn for, on a clock that only goes
	// forward while the plugin runs.
	Time time.Duration
	// Settings holds the value of each of the plugin's settings for this
	// picture. It is only to be read.
	Settings Values
}

// Values holds the value of settings, by key.
type Values map[string]string

// On says whether the [Toggle] named key is on.
func (v Values) On(key string) bool { return v[key] == "true" }

// Picture is a picture a plugin drew.
type Picture struct {
	// Width and Height are in pixels: at most 3840 by 2160, or 2160 by 3840.
	Width, Height int
	// RGBA holds the pixels, 4 bytes each: red, green, blue and straight
	// alpha, row after row from the top.
	RGBA []byte
}

// NewPicture makes a transparent picture.
func NewPicture(width, height int) *Picture {
	size, ok := pictureBytes(width, height)
	if !ok {
		size = 0 // Told as a wrong size once it is drawn.
	}
	return &Picture{Width: width, Height: height, RGBA: make([]byte, size)}
}

// Frame is a picture of a source, to be filtered in place.
type Frame struct {
	// Instance numbers the source. A filter that remembers something from
	// one picture to the next keeps it apart for each.
	Instance uint32
	// Time is when the picture was handed over, on a clock that only goes
	// forward while the plugin runs.
	Time time.Duration
	// Width and Height are in pixels, at most 1920 by 1080 or 1080 by 1920.
	// They may change from one picture to the next.
	Width, Height int
	// RGBA holds the pixels, laid out as in [Picture].
	RGBA []byte
}

// Block is a block of sound, to be changed in place.
type Block struct {
	// Instance numbers the place of the mixer the block is for. An effect
	// that remembers something from one block to the next keeps it apart for
	// each, and starts a new number from silence.
	Instance uint32
	// SampleRate is the number of samples per second of one channel.
	SampleRate int
	// Channels is how many channels are interleaved in Samples.
	Channels int
	// Samples are from -1 to 1 at full scale.
	Samples []float32
}

// SoundAsk is how much of its own sound a plugin is asked for.
type SoundAsk struct {
	// Ms is the milliseconds to give.
	Ms int
}

// Sound is some of a plugin's own sound.
type Sound struct {
	// SampleRate is from 8,000 to 192,000 samples per second, and has to
	// make a whole number of samples of the milliseconds asked for. It stays
	// the same while the plugin runs.
	SampleRate int
	// Channels is from 1 to 8, and stays the same while the plugin runs.
	Channels int
	// Samples are the milliseconds asked for, no more and no less, with
	// their channels interleaved; or none at all for silence.
	Samples []float32
}

// OnAir is how the stream of a platform stands.
type OnAir string

// How the stream of a platform stands.
const (
	// Live is on air: Viewers holds how many watch.
	Live OnAir = "live"
	// Offline is not on air.
	Offline OnAir = "offline"
	// Unknown may be on air, and nobody knows how many watch.
	Unknown OnAir = "unknown"
)

// Audience is the viewers of one platform the user streams to.
type Audience struct {
	// Platform is "twitch", "youtube", "kick", "tiktok" and the like.
	Platform string
	// State is how its stream stands.
	State OnAir
	// Viewers is how many people watch. It means something only when State
	// is [Live].
	Viewers uint64
}

// Stream describes an encoded stream.
type Stream struct {
	// Video is its video track.
	Video StreamVideo
	// Audio is its audio tracks.
	Audio []StreamAudio
}

// StreamVideo is the video track of a stream.
type StreamVideo struct {
	// Codec is "h264", "hevc" or "av1".
	Codec string
	// Width and Height are in pixels.
	Width, Height int
	// FPSNum over FPSDen is the number of frames per second.
	FPSNum, FPSDen int
	// Framing is how packets are laid out: "annex-b" (start codes),
	// "length-prefixed-4" (each unit behind its length, 4 bytes big-endian)
	// or "obu" (AV1).
	Framing string
	// Config is the decoder configuration record of the codec, in
	// hexadecimal.
	Config string
}

// StreamAudio is an audio track of a stream.
type StreamAudio struct {
	// Codec is "aac", "opus" or the name of another one.
	Codec string
	// SampleRate is in samples per second.
	SampleRate int
	// Channels is how many it has.
	Channels int
	// Config is the decoder configuration of the codec, in hexadecimal.
	Config string
}

// Packet is one encoded packet of a stream.
type Packet struct {
	// IsAudio tells a packet of an audio track from one of the video.
	IsAudio bool
	// AudioTrack is the track in [Stream.Audio], when IsAudio is true.
	AudioTrack int
	// PTS is when it is shown or heard, and DTS when it is decoded, from the
	// start of the stream. Either may be negative.
	PTS, DTS time.Duration
	// Keyframe says that decoding can start here.
	Keyframe bool
	// Data is the encoded bytes.
	Data []byte
}

// The pipes of the protocol. They are taken when the program starts, before
// any code of the plugin runs, so that nothing it prints gets in the way.
var protocolIn, protocolOut = os.Stdin, os.Stdout

func init() { os.Stdout = os.Stderr }

var running atomic.Bool

// Run speaks with Open Record until it stops the plugin, and calls the
// handlers of plugin meanwhile. It returns nil once Open Record asked the
// plugin to stop or closed: the program then ends at once.
//
// It can be called once.
func Run(plugin Plugin) error {
	if running.Swap(true) {
		return errors.New("openrecord: Run was called twice")
	}
	info, err := protocolIn.Stat()
	if err == nil && info.Mode()&os.ModeCharDevice != 0 {
		return errors.New("openrecord: this program is a plugin, started by Open Record: package it and install it in Settings > Plugins")
	}
	return serve(plugin, protocolIn, protocolOut)
}

func serve(plugin Plugin, in io.Reader, out io.Writer) error {
	if plugin.ID == "" || plugin.Version == "" {
		return errors.New("openrecord: Plugin.ID and Plugin.Version are the ones of plugin.json, and cannot be empty")
	}
	s := newSession(plugin, in, out)
	if err := s.greet(); err != nil {
		return err
	}
	if err := checkSettings(plugin.Settings); err != nil {
		s.host.Log(err.Error())
		return err
	}
	go s.read()
	go s.work()
	<-s.ending
	select {
	case <-s.worked:
	case <-time.After(stopTime):
	}
	if s.asked {
		s.out.goodbye()
	}
	if s.cause != nil {
		return fmt.Errorf("openrecord: %w", s.cause)
	}
	return nil
}
