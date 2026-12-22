# Plugins and the marketplace

Part of the [Open Record user guide](../user-guide.md). Checked against
commit `af471e9c`.

**In short: there is no way to install a plugin from the app yet, and
the Marketplace tab cannot browse anything.** Settings > Plugins lists
the plugins already installed in your plugins folder and turns them on
or off.

## What a plugin is

A plugin is a separate program that Open Record starts and talks to. It
runs as a program on your computer, with your rights: it can read and
change your files and use the network. Install one only if you trust its
publisher. Open Record checks each plugin's files and its publisher's
signature before it starts it, and on Windows runs it with a memory
limit and a share of the processor, ended with Open Record.

A plugin that provides a video source, a picture or a text, is shown in a
scene: in Production, add a **Plugin** source and pick it in the item's
menu. In this build a plugin cannot add an audio effect or a destination
to the app yet.

## Settings > Plugins

**Installed plugins** lists each plugin with its publisher, version,
size, its **Permissions**, and its state: **Off**, **Starting**,
**Running**, or stopped and starting again soon after a fault.

- **Turn on…** first shows "Allow" followed by the plugin's name and a
  question mark: who publishes it, the permissions it asks for (such as
  **Switch the live scene**, **Show notifications**, **Provide a video
  source**, **Provide an audio source**, or seeing whether you are
  recording or streaming), and the warning that it runs as a program
  with your rights. Tick **I understand and want to allow this**, then
  **Allow and turn on**; **Cancel** leaves it off.
- **Turn off** stops it.

A plugin is refused, with the reason in words, when its package is not
signed by a key you trust, its files changed since it was installed, it
is not a valid Open Record plugin, it needs another version of Open
Record or another system, or it needs permissions you did not grant.

The plugins you turned on start again at the next launch, except in
[safe mode](recovery.md#when-open-record-itself-crashes). When a plugin
stops unexpectedly, a notice says so and Open Record starts it again in
a moment; after 4 stops in 10 minutes it is turned off, and you can turn
it on again on this page.

The plugins and their data live in the `data` folder of your settings
folder, and the publishers you trust in `plugin-trust.json`. Until a
plugin is installed there the page reads "No plugin is installed.", and
nothing in the app installs one. Writing, packaging, signing and
installing a plugin are described for developers in the
[plugin SDK guide](../plugin-sdk.md).

Not in this build: installing, updating and removing plugins from the
page.

## The Marketplace tab

The **Marketplace** tab shows the categories plugins will come in:
**Sources**, **Audio effects**, **Widgets**, **Destinations** and
**Themes**, each marked **Not available yet**. As the tab says, it
cannot browse or install them yet. There is no online plugin registry in
this build.
