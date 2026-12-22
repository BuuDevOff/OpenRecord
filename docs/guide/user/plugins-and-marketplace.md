# Plugins and the marketplace

Part of the [Open Record user guide](../user-guide.md).

**In short: Settings > Plugins installs a plugin you already have as
files, signed by a publisher you trust, and updates, takes back or
uninstalls it. There is no online plugin registry, so the Marketplace tab
has nothing to browse.**

## What a plugin is

There are two kinds, and Open Record says which before it runs one:

- Most plugins are separate programs that Open Record starts and talks
  to. Such a plugin runs on your computer with your rights: it can read
  your files and use the network. Install one only if you trust
  its publisher.
- Some **run in a sandbox** inside Open Record. Such a plugin can do only
  what its permissions say, such as showing notifications. It cannot read
  your files or use the network, and Open Record stops it when it takes
  too much time or memory.

Open Record checks each plugin's files and its publisher's
signature before it starts it, and on Windows runs a program with a memory
limit and a share of the processor, ended with Open Record.

A plugin that provides a video source, a picture or a text, is shown in a
scene: in Production, add a **Plugin** source and pick it in the item's
menu. In this build a plugin cannot add an audio effect or a destination
to the app yet.

## Whom you trust

Open Record accepts only plugins signed by a publisher you trust, and it
trusts nobody by itself. The publishers you trust are listed, each with a
name and a key, in `plugin-trust.json` in your settings folder; the
[plugin SDK guide](../plugin-sdk.md#signing-and-trust) shows its format.
There is no page for it yet: you edit the file, then start Open Record
again. Take a publisher's key from a place you know is theirs. While the
file is missing or lists nobody, the Plugins page says that every plugin
will be refused.

## Installing a plugin

A plugin comes as a folder. If it was sent to you packed in an archive,
extract it first.

1. In **Settings > Plugins**, choose **Install from a file…** and pick
   `openrecord-plugin.json` in the plugin's folder.
2. Open Record checks every file and shows what it found: the publisher,
   the version, the plugin's identifier, whose key signed it and each
   permission it asks for (such as **Switch the live scene**, **Show
   notifications** or **Provide a video source**). Nothing has been
   written yet.
3. Tick **I understand and want to allow this**, then **Allow and
   install**. **Cancel** or Escape installs nothing.

The plugin is installed turned off.

A package is refused, with the reason, when it is not signed, when it is
not signed with a key you trust, when a file is missing, was added or was
changed after it was signed, when the registry withdrew its version, when
it is in a newer format than this version reads, or when it needs another
version of Open Record or another system.

## Installed plugins

**Installed plugins** lists each plugin with its publisher, version, how
it runs, its **Permissions**, and its state: **Off**, **Starting**,
**Running**, stopped and starting again soon after a fault, or on and
waiting for the next normal launch after one in safe mode.

- **Turn on…** shows the permissions again and asks for the same box
  before **Allow and turn on**. **Turn off** stops the plugin.
- **Update from a file…** picks another version of the same plugin and
  shows it as above, with the permissions it adds marked as new. The
  version it replaces is kept.
- **Go back to** the version kept removes the newer one. If that version
  needs a permission the newer one did not ask for, the plugin stays off
  until you install it from its file again.
- **Uninstall…** removes the plugin's files. The data it saved is kept
  unless you tick **Also delete the data it saved**.

A plugin that is on is stopped before its files change, and after an
update or a return to the version kept it is started again.

The plugins you turned on start again at the next launch, except in
[safe mode](recovery.md#when-open-record-itself-crashes). When a plugin
stops unexpectedly, a notice says so and Open Record starts it again in
a moment; after 4 stops in 10 minutes it is turned off, and you can turn
it on again on this page.

The plugins and their data live in the `data` folder of your settings
folder.

## The Marketplace tab

Browsing plugins needs a registry, an online list of them. Open Record
has none yet, and the tab says so: there is nothing to browse, search or
update there. If your `plugin-trust.json` names a registry, the tab says
that this version connects to none. **Open Settings > Plugins** leads to
the page above. The categories a registry will use, **Sources**, **Audio
effects**, **Widgets**, **Destinations** and **Themes**, are listed for
information.
