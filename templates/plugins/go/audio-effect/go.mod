// A copy of this folder is a project of its own: put your module's name here,
// and your identifier and version in main.go and plugin.json.
module example.org/audio-effect

go 1.24

require github.com/BuuDevOff/OpenRecord/sdk/go v0.0.0

// The kit next to this template. In a copy, take the published one instead:
// the README says how.
replace github.com/BuuDevOff/OpenRecord/sdk/go => ../../../../sdk/go
