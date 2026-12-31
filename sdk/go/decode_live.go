package openrecord

import (
	"math"
	"time"
)

// liveField reads one field of the messages of host API 0.1.4.
func (m *hostMessage) liveField(at *cursor, seen *field, key []byte) bool {
	if m.live == nil {
		m.live = &live{}
	}
	l := m.live
	switch string(key) {
	case "listener":
		return seen.add(fieldListener) && at.int(&l.heard.Listener, math.MaxUint32)
	case "peak":
		return seen.add(fieldPeak) && at.levels(&l.heard.Peak)
	case "rms":
		return seen.add(fieldRMS) && at.levels(&l.heard.RMS)
	case "bands":
		return seen.add(fieldBands) && at.levels(&l.heard.Bands)
	case "wave":
		return seen.add(fieldWave) && at.levels(&l.heard.Wave)
	case "playing":
		if !seen.add(fieldPlaying) || at.null() {
			return true
		}
		l.playing = &Playing{}
		return l.playing.read(at)
	case "art_bytes":
		return seen.add(fieldArtBytes) && at.int(&l.artBytes, math.MaxUint32)
	case "events":
		return seen.add(fieldEvents) && at.list(func() bool {
			var input Input
			ok := input.read(at)
			l.inputs = append(l.inputs, input)
			return ok
		})
	case "paused":
		return seen.add(fieldPaused) && at.bool(&l.paused)
	case "action":
		return seen.add(fieldAction) && at.text(&l.action)
	case "active":
		return seen.add(fieldActive) && (at.null() || at.text(&l.active))
	case "names":
		return seen.add(fieldNames) && at.list(func() bool {
			var name string
			ok := at.text(&name)
			l.names = append(l.names, name)
			return ok
		})
	}
	return false
}

func (p *Playing) read(at *cursor) bool {
	var seen field
	milliseconds := func(into *time.Duration) bool {
		var value uint64
		ok := at.uint(&value, math.MaxUint64)
		const most = math.MaxInt64 / uint64(time.Millisecond)
		*into = time.Duration(min(value, most)) * time.Millisecond
		return ok
	}
	return at.object(func(key []byte) bool {
		switch string(key) {
		case "player":
			return seen.add(1) && at.text(&p.Player)
		case "title":
			return seen.add(2) && at.text(&p.Title)
		case "artist":
			return seen.add(4) && at.text(&p.Artist)
		case "album":
			return seen.add(8) && at.text(&p.Album)
		case "playing":
			return seen.add(16) && at.bool(&p.Playing)
		case "position_ms":
			return seen.add(32) && milliseconds(&p.Position)
		case "duration_ms":
			return seen.add(64) && milliseconds(&p.Duration)
		case "at_us":
			return seen.add(128) && at.since(&p.At)
		}
		return false
	}) && seen == 255
}

// read reads one input: exactly the fields of its kind.
func (i *Input) read(at *cursor) bool {
	const (
		what field = 1 << iota
		code
		button
		padButton
		down
		dx
		dy
		pad
		axis
		value
	)
	var seen field
	ok := at.object(func(key []byte) bool {
		switch string(key) {
		case "what":
			return seen.add(what) && at.text(&i.What)
		case "code":
			return seen.add(code) && at.text(&i.Code)
		case "button":
			if at.peek() == '"' {
				return seen.add(padButton) && at.text(&i.PadButton)
			}
			return seen.add(button) && at.int(&i.Button, math.MaxUint8)
		case "down":
			return seen.add(down) && at.bool(&i.Down)
		case "dx":
			return seen.add(dx) && at.signed(&i.DX, math.MaxInt32)
		case "dy":
			return seen.add(dy) && at.signed(&i.DY, math.MaxInt32)
		case "pad":
			return seen.add(pad) && at.int(&i.Pad, math.MaxUint8)
		case "axis":
			return seen.add(axis) && at.text(&i.Axis)
		case "value":
			return seen.add(value) && at.signed(&i.Value, math.MaxInt16)
		}
		return false
	})
	needed := map[string]field{
		InputKey:       code | down,
		InputButton:    button | down,
		InputMove:      dx | dy,
		InputWheel:     dy,
		InputPadButton: pad | padButton | down,
		InputPadAxis:   pad | axis | value,
	}[i.What]
	return ok && needed != 0 && seen == needed|what
}

// levels reads numbers of 16 bits.
func (c *cursor) levels(into *[]uint16) bool {
	return c.list(func() bool {
		var level uint64
		ok := c.uint(&level, math.MaxUint16)
		*into = append(*into, uint16(level))
		return ok
	})
}

// signed reads a whole number from -most-1 to most.
func (c *cursor) signed(into *int, most uint64) bool {
	negative := c.skip('-')
	if negative {
		most++
	}
	ok := c.int(into, most)
	if negative {
		*into = -*into
	}
	return ok
}
