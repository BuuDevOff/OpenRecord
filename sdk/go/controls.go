package openrecord

import (
	"encoding/json"
	"errors"
	"fmt"
	"image/color"
	"math"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

// The limits of the settings of host API 0.1.4.
const (
	maxSettingText    = 1024
	maxExtensions     = 8
	maxExtensionBytes = 16
)

// When shows a setting only while another one, before it in the list, has a
// value. The zero When always shows it.
type When struct {
	// Key is the key of the other setting.
	Key string
	// Value is the value it needs.
	Value string
}

// Slider is a setting that holds a number. Read it with [Values.Number].
// Needs host API 0.1.4, as the settings below: a source then keeps its
// [Ask.Picture] while its settings change.
type Slider struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
	// Min and Max are the ends, and Step goes from one value to the next.
	Min, Max, Step float64
	// Default is the first one.
	Default float64
	// OnlyWhen shows it only while another setting has a value.
	OnlyWhen When
}

// Color is a setting that holds a color. Read it with [Values.Color].
type Color struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
	// Default is the first one, with straight alpha.
	Default color.NRGBA
	// OnlyWhen shows it only while another setting has a value.
	OnlyWhen When
}

// Text is a setting that holds a text on one line.
type Text struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
	// Default is the first one, which may be empty.
	Default string
	// MaxChars is the most characters it has, 1 to 1,024.
	MaxChars int
	// OnlyWhen shows it only while another setting has a value.
	OnlyWhen When
}

// File is a setting that holds a file of the user's, 16 MiB at most. Its
// value is the path of a copy in the plugin's working folder, or empty.
type File struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
	// Extensions are the 1 to 8 ends of name taken, such as "json", in lower
	// case.
	Extensions []string
	// OnlyWhen shows it only while another setting has a value.
	OnlyWhen When
}

// SoundPick is a setting that holds a sound of the mixer, for [Host.Listen].
// An empty value is the whole mix. Needs audio-analysis.
type SoundPick struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
}

// Number is the value of the [Slider] named key.
func (v Values) Number(key string) float64 {
	number, _ := strconv.ParseFloat(v[key], 64) // 0 for what is no number.
	return number
}

// Color is the value of the [Color] named key; transparent black for what is
// no color.
func (v Values) Color(key string) color.NRGBA {
	digits, ok := strings.CutPrefix(v[key], "#")
	parts, err := strconv.ParseUint(digits, 16, 32)
	if !ok || err != nil || len(digits) != 8 {
		return color.NRGBA{}
	}
	return color.NRGBA{uint8(parts >> 24), uint8(parts >> 16), uint8(parts >> 8), uint8(parts)}
}

func (w When) pair() []string {
	if w == (When{}) {
		return nil
	}
	return []string{w.Key, w.Value}
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (s Slider) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type     string   `json:"type"`
		Key      string   `json:"key"`
		Label    Label    `json:"label"`
		Min      float64  `json:"min"`
		Max      float64  `json:"max"`
		Step     float64  `json:"step"`
		Default  float64  `json:"default"`
		OnlyWhen []string `json:"only_when,omitempty"`
	}{"number", s.Key, s.Label, s.Min, s.Max, s.Step, s.Default, s.OnlyWhen.pair()})
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (c Color) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type     string   `json:"type"`
		Key      string   `json:"key"`
		Label    Label    `json:"label"`
		Default  string   `json:"default"`
		OnlyWhen []string `json:"only_when,omitempty"`
	}{"color", c.Key, c.Label, c.initial(), c.OnlyWhen.pair()})
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (t Text) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type     string   `json:"type"`
		Key      string   `json:"key"`
		Label    Label    `json:"label"`
		Default  string   `json:"default"`
		MaxChars int      `json:"max_chars"`
		OnlyWhen []string `json:"only_when,omitempty"`
	}{"text", t.Key, t.Label, t.Default, t.MaxChars, t.OnlyWhen.pair()})
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (f File) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type       string   `json:"type"`
		Key        string   `json:"key"`
		Label      Label    `json:"label"`
		Extensions []string `json:"extensions"`
		OnlyWhen   []string `json:"only_when,omitempty"`
	}{"file", f.Key, f.Label, f.Extensions, f.OnlyWhen.pair()})
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (s SoundPick) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type  string `json:"type"`
		Key   string `json:"key"`
		Label Label  `json:"label"`
	}{"sound", s.Key, s.Label})
}

func (s Slider) name() string    { return s.Key }
func (c Color) name() string     { return c.Key }
func (t Text) name() string      { return t.Key }
func (f File) name() string      { return f.Key }
func (s SoundPick) name() string { return s.Key }

func (s Slider) initial() string { return strconv.FormatFloat(s.Default, 'f', -1, 64) }
func (c Color) initial() string {
	return fmt.Sprintf("#%02x%02x%02x%02x", c.Default.R, c.Default.G, c.Default.B, c.Default.A)
}
func (t Text) initial() string      { return t.Default }
func (f File) initial() string      { return "" }
func (s SoundPick) initial() string { return "" }

func (s Slider) when() When    { return s.OnlyWhen }
func (c Color) when() When     { return c.OnlyWhen }
func (t Text) when() When      { return t.OnlyWhen }
func (f File) when() When      { return f.OnlyWhen }
func (s SoundPick) when() When { return When{} }

func (s Slider) check() error {
	for _, number := range []float64{s.Min, s.Max, s.Step, s.Default} {
		if math.IsNaN(number) || math.IsInf(number, 0) {
			return errors.New("a number of the slider is not finite")
		}
	}
	if s.Min >= s.Max || s.Step <= 0 || s.Step > s.Max-s.Min || s.Default < s.Min || s.Default > s.Max {
		return errors.New("a slider goes from Min to a larger Max, by a Step that fits between them, and starts there")
	}
	return s.Label.check()
}

func (c Color) check() error     { return c.Label.check() }
func (s SoundPick) check() error { return s.Label.check() }

func (t Text) check() error {
	if t.MaxChars < 1 || t.MaxChars > maxSettingText {
		return fmt.Errorf("a text has 1 to %d characters at most", maxSettingText)
	}
	if utf8.RuneCountInString(t.Default) > t.MaxChars || !isValue(t.Default) {
		return errors.New("the default is longer than MaxChars, or not one line of text")
	}
	return t.Label.check()
}

func (f File) check() error {
	if len(f.Extensions) == 0 || len(f.Extensions) > maxExtensions {
		return fmt.Errorf("a file has 1 to %d ends of name", maxExtensions)
	}
	for _, end := range f.Extensions {
		wrong := func(r rune) bool { return r > unicode.MaxASCII || !isLowerOrDigit(byte(r)) }
		if end == "" || len(end) > maxExtensionBytes || strings.ContainsFunc(end, wrong) {
			return fmt.Errorf("the end of name %q is not 1 to %d of a-z and 0-9", end, maxExtensionBytes)
		}
	}
	return f.Label.check()
}

// isValue says whether text may be the value of a setting.
func isValue(text string) bool {
	return len(text) <= maxValueBytes && utf8.ValidString(text) && !strings.ContainsFunc(text, unicode.IsControl)
}
