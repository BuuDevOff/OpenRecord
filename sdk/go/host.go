package openrecord

import (
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"strings"
	"sync"
	"time"
	"unicode"
	"unicode/utf8"
)

// ErrStopped is returned by a request once Open Record stops the plugin.
var ErrStopped = errors.New("openrecord: the plugin is being stopped")

// Refusal is why Open Record did not do what it was asked. Compare with
// errors.Is:
//
//	if errors.Is(err, openrecord.ErrOverQuota) { ... }
type Refusal string

// Why a request was refused.
const (
	// ErrNotGranted is a permission the user did not give, or that
	// plugin.json does not ask for.
	ErrNotGranted Refusal = "not-granted"
	// ErrOverQuota is a request past a limit: 10 notifications a minute, or
	// the bytes of storage in plugin.json.
	ErrOverQuota Refusal = "over-quota"
	// ErrInvalid is a request that breaks a rule of the protocol, or that
	// needs a higher host_api in plugin.json.
	ErrInvalid Refusal = "invalid"
	// ErrFailed is a request Open Record could not carry out.
	ErrFailed Refusal = "failed"
)

// Error says it in words.
func (r Refusal) Error() string {
	switch r {
	case ErrNotGranted:
		return "openrecord: refused, the plugin does not hold the permission"
	case ErrOverQuota:
		return "openrecord: refused, over a limit"
	case ErrInvalid:
		return "openrecord: refused, not valid"
	default:
		return "openrecord: Open Record could not do it"
	}
}

// The limits of texts and keys.
const (
	maxTextChars   = 256
	maxWidgetChars = 1024
	maxKeyBytes    = 64
	logsPerMinute  = 60
)

// Host is Open Record, as a plugin sees it. It is safe to use from several
// goroutines.
//
// A request waits for its answer. When it is refused the error is a
// [Refusal]; once the plugin is being stopped it is [ErrStopped].
type Host struct {
	session *session
	granted []string
	api     string

	logs       sync.Mutex
	logsSince  time.Time
	logsWithin int
}

// PluginID is the plugin's identifier.
func (h *Host) PluginID() string { return h.session.plugin.ID }

// Version is the plugin's version.
func (h *Host) Version() string { return h.session.plugin.Version }

// API is the version of the host API Open Record offers, such as "0.1.3".
func (h *Host) API() string { return h.api }

// Granted lists the permissions the plugin holds, by their names in
// plugin.json.
func (h *Host) Granted() []string { return slices.Clone(h.granted) }

// Holds says whether the plugin holds the permission named capability, such
// as "notify" or "storage".
func (h *Host) Holds(capability string) bool {
	return slices.Contains(h.granted, capability)
}

// Notify shows a notification: 1 to 256 characters on one line. Needs the
// notify permission.
func (h *Host) Notify(text string) error {
	if !isText(text) {
		return fmt.Errorf("%w: a notification is 1 to %d characters on one line", ErrInvalid, maxTextChars)
	}
	return h.request(struct {
		Op   string `json:"op"`
		Text string `json:"text"`
	}{"notify", text})
}

// Store keeps value under key in the plugin's storage, in place of what the
// key held. A key is 1 to 64 of a-z, 0-9, "-", "_" and ".", and starts with
// a letter or a digit. Needs the storage permission.
//
// Protocol 1 has no way to read a value back. A plugin that needs one keeps a
// file in its working folder, which is its own.
func (h *Host) Store(key, value string) error {
	if !isKey(key) {
		return fmt.Errorf("%w: a storage key is 1 to %d of a-z, 0-9, '-', '_' and '.', and not a name Windows reserves", ErrInvalid, maxKeyBytes)
	}
	if !utf8.ValidString(value) {
		return fmt.Errorf("%w: a stored value is UTF-8 text", ErrInvalid)
	}
	return h.request(struct {
		Op    string `json:"op"`
		Key   string `json:"key"`
		Value string `json:"value"`
	}{"store", key, value})
}

// ShowText shows a text, which Open Record draws, in place of the plugin's
// pictures: at most 1,024 characters, on several lines if need be. While it is
// shown [Plugin.Draw] is not called; an empty text brings the pictures back.
// Needs the video-source permission.
func (h *Host) ShowText(text string) error {
	if !isWidgetText(text) {
		return fmt.Errorf("%w: a text shown is at most %d characters, with no control character but the line feed", ErrInvalid, maxWidgetChars)
	}
	return h.request(struct {
		Op   string `json:"op"`
		Text string `json:"text"`
	}{"show-text", text})
}

// OfferSettings replaces the settings the user can set on each source that
// shows the plugin, at most once a second. [Plugin.Settings] offers the first
// ones. Needs the video-source permission and host API 0.1.3.
func (h *Host) OfferSettings(settings []Setting) error {
	if err := checkSettings(settings); err != nil {
		return err
	}
	return h.request(struct {
		Op       string    `json:"op"`
		Settings []Setting `json:"settings"`
	}{"offer-settings", append([]Setting{}, settings...)})
}

// Log writes a line to Open Record's log, which keeps it in developer mode
// only. It is cut to 256 characters, and lines past 60 a minute are dropped.
func (h *Host) Log(text string) {
	if text = logLine(text); text == "" || !h.mayLog(time.Now()) {
		return
	}
	body, err := json.Marshal(struct {
		Type string `json:"type"`
		Text string `json:"text"`
	}{"log", text})
	if err == nil {
		_ = h.session.out.message(body) // The reader sees a closed pipe too.
	}
}

func (h *Host) mayLog(now time.Time) bool {
	h.logs.Lock()
	defer h.logs.Unlock()
	if h.logsSince.IsZero() || now.Sub(h.logsSince) >= time.Minute {
		h.logsSince, h.logsWithin = now, 0
	}
	h.logsWithin++
	return h.logsWithin <= logsPerMinute
}

func (h *Host) request(call any) error {
	id, answer, err := h.session.expect()
	if err != nil {
		return err
	}
	defer h.session.answered(id)
	body, err := json.Marshal(struct {
		Type string `json:"type"`
		ID   uint64 `json:"id"`
		Call any    `json:"call"`
	}{"request", id, call})
	if err != nil {
		return err
	}
	if err := h.session.out.message(body); err != nil {
		return err
	}
	return <-answer
}

func isText(text string) bool {
	return text != "" && isLines(text, maxTextChars) && !strings.Contains(text, "\n")
}

func isWidgetText(text string) bool { return isLines(text, maxWidgetChars) }

// isLines says whether text is at most most characters, with no control
// character but the line feed.
func isLines(text string, most int) bool {
	return utf8.ValidString(text) && utf8.RuneCountInString(text) <= most &&
		!strings.ContainsFunc(text, func(r rune) bool { return r != '\n' && unicode.IsControl(r) })
}

// logLine makes a line of the log of any text.
func logLine(text string) string {
	line := []rune(strings.TrimSpace(strings.ToValidUTF8(text, "\uFFFD")))
	for i, r := range line {
		if unicode.IsControl(r) {
			line[i] = ' '
		}
	}
	return string(line[:min(len(line), maxTextChars)])
}

// isKey says whether key may name a stored value: also a file name every
// system keeps as written.
func isKey(key string) bool {
	if key == "" || len(key) > maxKeyBytes || strings.HasSuffix(key, ".") {
		return false
	}
	for i := range len(key) {
		letter := isLowerOrDigit(key[i])
		if !letter && (i == 0 || !strings.ContainsRune("-_.", rune(key[i]))) {
			return false
		}
	}
	name, _, _ := strings.Cut(key, ".")
	switch name {
	case "con", "prn", "aux", "nul":
		return false
	}
	port := len(name) == 4 && (strings.HasPrefix(name, "com") || strings.HasPrefix(name, "lpt"))
	return !port || name[3] < '1' || name[3] > '9'
}

func isLowerOrDigit(b byte) bool { return 'a' <= b && b <= 'z' || '0' <= b && b <= '9' }
