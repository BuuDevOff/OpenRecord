# Go widget

Shows a text that Open Record draws, `Ticks: 1`, `Ticks: 2` and so on, about
once a second. It needs the `video-source` permission.

## In your own repository

Copy this folder, then:

1. put your module's name in `go.mod`, your identifier and version in
   `main.go` (`ID`, `Version`) and the same two in `plugin.json`: Open
   Record stops a plugin whose two do not agree;
2. take the published kit instead of the one next to the template:

```bash
go mod edit -dropreplace=github.com/BuuDevOff/OpenRecord/sdk/go
go get github.com/BuuDevOff/OpenRecord/sdk/go@main
```

## Build for the four systems

Go builds for every system from any of them, without a C compiler:

```bash
for t in windows/amd64/windows-x86_64/widget.exe linux/amd64/linux-x86_64/widget darwin/amd64/macos-x86_64/widget darwin/arm64/macos-aarch64/widget; do IFS=/ read -r os arch system name <<< "$t"; CGO_ENABLED=0 GOOS=$os GOARCH=$arch go build -trimpath -ldflags="-s -w" -o "build/$system/$name" . || break; done
```

The same in PowerShell:

```powershell
$env:CGO_ENABLED = 0; foreach ($t in 'windows/amd64/windows-x86_64/widget.exe', 'linux/amd64/linux-x86_64/widget', 'darwin/amd64/macos-x86_64/widget', 'darwin/arm64/macos-aarch64/widget') { $env:GOOS, $env:GOARCH, $system, $name = $t -split '/'; go build -trimpath -ldflags='-s -w' -o "build/$system/$name" . }; Remove-Item Env:GOOS, Env:GOARCH, Env:CGO_ENABLED
```

## Package and sign

```bash
openrecord-plugin-pack new-key "$HOME/publisher.seed"
openrecord-plugin-pack pack plugin.json "$HOME/publisher.seed" package windows-x86_64=build/windows-x86_64/widget.exe linux-x86_64=build/linux-x86_64/widget macos-x86_64=build/macos-x86_64/widget macos-aarch64=build/macos-aarch64/widget
```

Make the key once. It is your secret: keep it out of the repository, and keep
a copy. [`docs/guide/plugin-sdk.md`](../../../../docs/guide/plugin-sdk.md)
says where the packaging tool comes from, and
[`sdk/go`](../../../../sdk/go/README.md) describes the kit.
