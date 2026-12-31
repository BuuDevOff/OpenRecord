package openrecord

import (
	"fmt"
	"slices"
	"time"
)

// The limits of what a plugin may ask to be told.
const (
	maxListeners  = 8
	maxBands      = 128
	maxWavePoints = 512
	maxPerSecond  = 60
	maxActions    = 16
	maxArtBytes   = 4 * 1024 * 1024
)

// Listening is what to be told of a sound: see [Host.Listen].
type Listening struct {
	// Sound is the value of a [SoundPick]; empty for the whole mix.
	Sound string
	// Bands is how many bands for each side, 0 to 128.
	Bands int
	// Wave is how many points of the wave, 0 to 512.
	Wave int
	// PerSecond is how many times a second at most, 1 to 60. 0 is 30.
	PerSecond int
}

// Heard is what was heard of a sound. Levels are 0 to 65535, for full scale.
type Heard struct {
	// Listener is the number given to [Host.Listen].
	Listener int
	// Time is when, on the clock of [Ask.Time].
	Time time.Duration
	// Peak is the highest sample of the left and of the right.
	Peak []uint16
	// RMS is the level of the left and of the right.
	RMS []uint16
	// Bands are low to high, left then right: 0 for -90 dBFS or less, evenly
	// in decibels.
	Bands []uint16
	// Wave holds the points of the wave, both sides mixed: 32768 is silence.
	Wave []uint16
}

// Playing is what the computer plays. A text is empty when it is not known.
type Playing struct {
	// Player is the name of the player.
	Player string
	// Title, Artist and Album are those of what it plays.
	Title, Artist, Album string
	// Playing says that it plays, rather than being paused.
	Playing bool
	// Position is where it was at At: count on from there while it plays.
	Position time.Duration
	// Duration is how long it is; 0 when it is not known.
	Duration time.Duration
	// At is when Position was true, on the clock of [Ask.Time].
	At time.Duration
}

// The kinds of [Input].
const (
	// InputKey is a key: Code and Down.
	InputKey = "key"
	// InputButton is a button of the mouse: Button and Down.
	InputButton = "button"
	// InputMove is how far the mouse moved: DX and DY.
	InputMove = "move"
	// InputWheel is the wheel: DY, 120 for a step.
	InputWheel = "wheel"
	// InputPadButton is a button of a gamepad: Pad, PadButton and Down.
	InputPadButton = "pad-button"
	// InputPadAxis is an axis of a gamepad: Pad, Axis and Value.
	InputPadAxis = "pad-axis"
)

// Input is one thing done with a keyboard, a mouse or a gamepad. The other
// fields than those of its kind are zero.
type Input struct {
	// What is its kind: [InputKey] and those after it.
	What string
	// Code is the place of a key on the keyboard, such as "KeyA" or
	// "ShiftLeft", whatever it writes.
	Code string
	// Button is 1 left, 2 right, 3 middle, 4 back or 5 forward.
	Button int
	// Down says that the key or the button is held.
	Down bool
	// DX is to the right, and DY down.
	DX, DY int
	// Pad numbers the gamepad, from 0.
	Pad int
	// PadButton is "south", "east", "west", "north", "l1", "r1", "l3", "r3",
	// "select", "start", "guide", "up", "down", "left" or "right".
	PadButton string
	// Axis is "lx", "ly", "rx", "ry", "l2" or "r2".
	Axis string
	// Value is -32767 to 32767: right and down are more.
	Value int
}

// Action is something the user can ask of the plugin, by a shortcut of their
// choice.
type Action struct {
	// ID is what [Plugin.Action] is given: 1 to 32 of a-z, 0-9, "-" and "_".
	ID string `json:"id"`
	// Label is what the user reads.
	Label Label `json:"label"`
}

// live holds the fields of the messages of host API 0.1.4.
type live struct {
	heard    Heard
	playing  *Playing
	artBytes int
	inputs   []Input
	paused   bool
	action   string
	active   string
	names    []string
}

// Listen asks to be told of a sound with [Plugin.Spectrum], as number
// listener, 0 to 7. Asking again changes it. Needs the audio-analysis
// permission and host API 0.1.4.
func (h *Host) Listen(listener int, wanted Listening) error {
	if wanted.PerSecond == 0 {
		wanted.PerSecond = 30
	}
	within := func(value, least, most int) bool { return least <= value && value <= most }
	if !within(listener, 0, maxListeners-1) || !within(wanted.Bands, 0, maxBands) ||
		!within(wanted.Wave, 0, maxWavePoints) || !within(wanted.PerSecond, 1, maxPerSecond) || !isValue(wanted.Sound) {
		return fmt.Errorf("%w: a listener is 0 to %d, with at most %d bands, %d points and %d times a second",
			ErrInvalid, maxListeners-1, maxBands, maxWavePoints, maxPerSecond)
	}
	return h.request(struct {
		Op        string `json:"op"`
		Listener  int    `json:"listener"`
		Sound     string `json:"sound"`
		Bands     int    `json:"bands"`
		Wave      int    `json:"wave"`
		PerSecond int    `json:"per_second"`
	}{"listen", listener, wanted.Sound, wanted.Bands, wanted.Wave, wanted.PerSecond})
}

// StopListening ends what [Host.Listen] began.
func (h *Host) StopListening(listener int) error {
	if listener < 0 || listener >= maxListeners {
		return fmt.Errorf("%w: a listener is 0 to %d", ErrInvalid, maxListeners-1)
	}
	return h.request(struct {
		Op       string `json:"op"`
		Listener int    `json:"listener"`
	}{"stop-listening", listener})
}

// WatchInputs asks to be told what the user does, of these kinds and no
// other, with [Plugin.Inputs]. None stops it. Needs the input-events
// permission and host API 0.1.4.
func (h *Host) WatchInputs(keyboard, mouse, gamepads bool) error {
	return h.request(struct {
		Op       string `json:"op"`
		Keyboard bool   `json:"keyboard"`
		Mouse    bool   `json:"mouse"`
		Gamepads bool   `json:"gamepads"`
	}{"watch-inputs", keyboard, mouse, gamepads})
}

// OfferActions lets the user give each action a shortcut, 16 at most, in
// place of those offered before. [Plugin.Action] is called for them. Needs
// the hotkeys permission and host API 0.1.4.
func (h *Host) OfferActions(actions []Action) error {
	if len(actions) > maxActions {
		return fmt.Errorf("%w: a plugin offers at most %d actions", ErrInvalid, maxActions)
	}
	for i, action := range actions {
		same := func(other Action) bool { return other.ID == action.ID }
		if !isSettingKey(action.ID) || slices.ContainsFunc(actions[:i], same) {
			return fmt.Errorf("%w: the id %q of action %d is there twice, or not 1 to %d of a-z, 0-9, '-' and '_'",
				ErrInvalid, action.ID, i, maxSettingKeyBytes)
		}
		if err := action.Label.check(); err != nil {
			return fmt.Errorf("%w: the action %q: %w", ErrInvalid, action.ID, err)
		}
	}
	return h.request(struct {
		Op      string   `json:"op"`
		Actions []Action `json:"actions"`
	}{"offer-actions", append([]Action{}, actions...)})
}

// handleLive calls the handler of a message of host API 0.1.4.
func (s *session) handleLive(e *event) {
	m, p := e.message.live, &s.plugin
	switch e.message.kind {
	case kindSpectrum:
		if p.Spectrum != nil {
			m.heard.Time = e.message.time
			s.report("Spectrum", p.Spectrum(s.host, &m.heard))
		}
	case kindNowPlaying:
		if p.NowPlaying != nil {
			s.report("NowPlaying", p.NowPlaying(s.host, m.playing, e.payload))
		}
	case kindInputs:
		if p.Inputs != nil {
			s.report("Inputs", p.Inputs(s.host, e.message.time, m.inputs))
		}
	case kindInputsPaused:
		if p.InputsPaused != nil {
			p.InputsPaused(s.host, m.paused)
		}
	case kindAction:
		if p.Action != nil {
			s.report("Action", p.Action(s.host, m.action))
		}
	case kindScenes:
		if p.Scenes != nil {
			s.report("Scenes", p.Scenes(s.host, m.active, m.names))
		}
	}
}

// replaces puts e in the place of one of the same sound that still waits: a
// plugin that is behind hears what is newest. The lock is held.
func (s *session) replaces(e event) bool {
	if e.message.kind != kindSpectrum {
		return false
	}
	for i := s.head; i < len(s.queue); i++ {
		waits := &s.queue[i].message
		if waits.kind == kindSpectrum && waits.live.heard.Listener == e.message.live.heard.Listener {
			s.queue[i] = e
			return true
		}
	}
	return false
}
