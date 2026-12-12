# Advanced Audio Routing Engine (owner specification)

Received from the owner on 2026-12-12. The text received ends inside
section 6 (Simple Mode); the remaining sections are pending and will be
added here when they arrive. TASK.md tracks the work as 6.1x to 6.1z,
next to the track mapping items 6.1a to 6.1w.

## 1. Role and objective

Act as a Senior Software Architect, Principal Rust Engineer, Digital
Signal Processing Engineer, and cross-platform system programming expert
specializing in Windows, Linux, and macOS.

Design and implement a production-grade Advanced Audio Routing Engine for
OpenRecord, featuring a fully interactive node-based audio routing editor.

The objective is to provide professional audio routing capabilities
without compromising OpenRecord's performance, memory efficiency,
reliability, or minimalist native user experience.

This must be a fully functional audio engine, not merely a visual
representation or UI prototype.

## 2. Engineering requirements

- Use Rust and native GPUI exclusively for the application interface.
- Do not use Electron, WebView, HTML, CSS, or JavaScript for the routing
  editor.
- Follow enterprise-grade software engineering conventions.
- Respect the existing hexagonal architecture.
- Apply idiomatic object-oriented Rust principles through encapsulation,
  composition, traits, polymorphism, and dependency inversion.
- Maintain strict separation between the audio engine, routing domain,
  platform adapters, persistence, and UI.
- Reuse existing components and avoid duplicated logic.
- Write all code, comments, identifiers, documentation, and Git commits in
  English.
- Inspect the existing repository before introducing new abstractions or
  dependencies.

## 3. Node-based audio routing editor

Implement an interactive graph editor allowing users to create audio
connections visually by dragging links between input and output ports.

The editor must support the following node categories.

Input nodes:

- Physical microphones.
- Audio interfaces.
- System audio.
- Application-specific audio.
- Game audio.
- Discord and communication applications.
- Browser audio.
- Media files.
- Music sources.
- Virtual audio devices.
- Capture cards.
- Network audio sources.
- Plugin-provided audio sources.

Processing nodes:

- Gain.
- Volume fader.
- Equalizer.
- Compressor.
- Limiter.
- Noise gate.
- Expander.
- Noise suppression.
- Reverb.
- Delay.
- Stereo balance.
- Channel splitter.
- Channel merger.
- Mono-to-stereo conversion.
- Stereo-to-mono conversion.
- Sample-rate conversion.
- VST3 and CLAP effects where supported.

Routing nodes:

- Audio buses.
- Submixes.
- Groups.
- Master mix.
- Auxiliary sends.
- Monitoring buses.
- Audio splitters.
- Audio mergers.
- Sidechain inputs.
- Conditional routing nodes.

Output nodes:

- Recording audio tracks.
- Streaming audio tracks.
- VOD audio tracks.
- Physical audio outputs.
- Headphone monitoring.
- Virtual audio outputs.
- Independent streaming destinations.
- Replay buffer audio tracks.

## 4. Visual connection system

Implement a professional visual patchbay with:

- Drag-and-drop connections between compatible ports.
- Smooth Bézier connection curves.
- Color-coded audio paths.
- Directional signal flow.
- Multiple connections from a single source.
- Multiple sources connected to a single destination.
- Independent left and right channel routing.
- Mono, stereo, and multichannel connections.
- Connection selection, deletion, duplication, and muting.
- Per-connection gain adjustment.
- Pre-fader and post-fader routing.
- Pre-effects and post-effects routing.
- Real-time signal activity indicators.
- Invalid connection prevention.
- Feedback-loop and circular-dependency detection.
- Clear error indicators for incompatible connections.

Never allow an invalid routing graph to compromise the active audio
engine.

## 5. Graph workspace

Build a native GPUI graph workspace featuring:

- Infinite canvas.
- Smooth zooming and panning.
- Mouse and keyboard navigation.
- Grid snapping.
- Node alignment.
- Multi-node selection.
- Selection rectangle.
- Copy, cut, paste, and duplicate.
- Undo and redo.
- Automatic graph layout.
- Collapsible node groups.
- Searchable node creation menu.
- Context menus.
- Optional minimap.
- Fit-to-view functionality.
- Focus on selected node.
- Customizable node colors.
- Persistent node positions.
- Keyboard shortcuts.

Optimize rendering through viewport culling, efficient hit testing,
cached geometry, and selective redraws.

Do not continuously redraw inactive portions of the graph.

## 6. Simple and Advanced modes

Both modes must operate on the same underlying routing model.

### Simple Mode

Provide a straightforward interface where users can assign audio sources
to recording and streaming tracks using checkboxes, dropdowns

> The received text stops here. Sections 6 (rest) onwards are pending.
