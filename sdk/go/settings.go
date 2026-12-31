package openrecord

import (
	"encoding/json"
	"fmt"
	"strings"
	"unicode"
	"unicode/utf8"
)

// The limits of settings.
const (
	maxSettings        = 16
	maxOptions         = 32
	maxSettingKeyBytes = 32
	maxValueBytes      = 4096
	maxLabelChars      = 64
)

// Label is a text by language, English at least, of 64 characters at most:
//
//	openrecord.Label{"en": "Platform", "fr": "Plateforme"}
type Label map[string]string

// Setting is something the user can set on a source: a [Choice], a [Toggle],
// an [Image], a [Slider], a [Color], a [Text], a [File] or a [SoundPick]. Its key is 1 to 32 of a-z, 0-9, "-" and "_".
type Setting interface {
	check() error
	name() string
	initial() string
	when() When
}

// Choice is a setting with one of several options.
type Choice struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
	// Options are the 1 to 32 options, in order.
	Options []Option
	// Default is the value of the option chosen at first.
	Default string
}

// Option is one option of a [Choice].
type Option struct {
	// Value is what the plugin is given when it is chosen.
	Value string `json:"value"`
	// Label is what the user reads.
	Label Label `json:"label"`
}

// Toggle is a setting that is on or off. Read it with [Values.On].
type Toggle struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
	// Default says whether it is on at first.
	Default bool
}

// Image is a setting that holds a picture of the user's. Its value is the
// path of a file in the plugin's working folder, or empty.
type Image struct {
	// Key is what its value comes back under.
	Key string
	// Label is what the user reads.
	Label Label
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (c Choice) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type    string   `json:"type"`
		Key     string   `json:"key"`
		Label   Label    `json:"label"`
		Options []Option `json:"options"`
		Default string   `json:"default"`
	}{"choice", c.Key, c.Label, c.Options, c.Default})
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (t Toggle) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type    string `json:"type"`
		Key     string `json:"key"`
		Label   Label  `json:"label"`
		Default bool   `json:"default"`
	}{"toggle", t.Key, t.Label, t.Default})
}

// MarshalJSON writes the setting as it crosses to Open Record.
func (i Image) MarshalJSON() ([]byte, error) {
	return json.Marshal(struct {
		Type  string `json:"type"`
		Key   string `json:"key"`
		Label Label  `json:"label"`
	}{"picture", i.Key, i.Label})
}

func (c Choice) name() string    { return c.Key }
func (t Toggle) name() string    { return t.Key }
func (i Image) name() string     { return i.Key }
func (c Choice) initial() string { return c.Default }
func (t Toggle) initial() string { return fmt.Sprint(t.Default) }
func (i Image) initial() string  { return "" }

func (c Choice) when() When { return When{} }
func (t Toggle) when() When { return When{} }
func (i Image) when() When  { return When{} }

func (t Toggle) check() error { return t.Label.check() }
func (i Image) check() error  { return i.Label.check() }

func (c Choice) check() error {
	if err := c.Label.check(); err != nil {
		return err
	}
	if len(c.Options) == 0 || len(c.Options) > maxOptions {
		return fmt.Errorf("a choice has 1 to %d options", maxOptions)
	}
	values := make(map[string]bool, len(c.Options))
	for _, option := range c.Options {
		if values[option.Value] {
			return fmt.Errorf("the option %q is there twice", option.Value)
		}
		if len(option.Value) > maxValueBytes || !utf8.ValidString(option.Value) || strings.ContainsFunc(option.Value, unicode.IsControl) {
			return fmt.Errorf("the option %q is not one line of text", option.Value)
		}
		if err := option.Label.check(); err != nil {
			return fmt.Errorf("the option %q: %w", option.Value, err)
		}
		values[option.Value] = true
	}
	if !values[c.Default] {
		return fmt.Errorf("the default %q is not one of the options", c.Default)
	}
	return nil
}

func (l Label) check() error {
	if _, ok := l["en"]; !ok {
		return fmt.Errorf(`the label has no English text, "en"`)
	}
	for language, text := range l {
		if strings.TrimSpace(text) == "" || !isLines(text, maxLabelChars) || strings.Contains(text, "\n") {
			return fmt.Errorf("the label in %q is not 1 to %d characters on one line", language, maxLabelChars)
		}
	}
	return nil
}

func checkSettings(settings []Setting) error {
	if len(settings) > maxSettings {
		return fmt.Errorf("%w: a plugin offers at most %d settings", ErrInvalid, maxSettings)
	}
	keys := make(map[string]bool, len(settings))
	for i, setting := range settings {
		if setting == nil {
			return fmt.Errorf("%w: setting %d is nil", ErrInvalid, i)
		}
		key := setting.name()
		if !isSettingKey(key) {
			return fmt.Errorf("%w: the key %q of setting %d is not 1 to %d of a-z, 0-9, '-' and '_'", ErrInvalid, key, i, maxSettingKeyBytes)
		}
		if keys[key] {
			return fmt.Errorf("%w: two settings have the key %q", ErrInvalid, key)
		}
		if when := setting.when(); when != (When{}) && !keys[when.Key] {
			return fmt.Errorf("%w: the setting %q depends on %q, which is not before it", ErrInvalid, key, when.Key)
		}
		keys[key] = true
		if err := setting.check(); err != nil {
			return fmt.Errorf("%w: the setting %q: %w", ErrInvalid, key, err)
		}
	}
	return nil
}

func isSettingKey(key string) bool {
	for i := range len(key) {
		if !isLowerOrDigit(key[i]) && key[i] != '-' && key[i] != '_' {
			return false
		}
	}
	return key != "" && len(key) <= maxSettingKeyBytes
}
