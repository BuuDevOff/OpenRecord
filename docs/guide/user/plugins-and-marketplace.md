# Plugins and the marketplace

Part of the [Open Record user guide](../user-guide.md).

**In short: Settings > Plugins installs a plugin you already have as
files, signed by a publisher you trust, and updates, takes back or
uninstalls it. The Marketplace tab browses a plugin registry you name
yourself; Open Record has none of its own.**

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
menu. A plugin that provides an audio source is heard in the mixer: turn
it on, then add it in Settings > Audio > **Sources**
([Audio routing and the mixer](audio.md#inputs)). In this build a plugin
cannot add an audio effect or a destination to the app yet.

## Whom you trust

Open Record accepts only plugins signed by a publisher you trust, and it
trusts nobody by itself. The publishers you trust are listed, each with a
name and a key, in `plugin-trust.json` in the plugins folder
(**Open plugins folder**, in Settings > Plugins, opens it); the
[plugin SDK guide](../plugin-sdk.md#signing-and-trust) shows its format.
There is no page for it yet: you edit the file, then start Open Record
again. Take a publisher's key from a place you know is theirs. While the
file is missing or lists nobody, the Plugins page says that every plugin
will be refused. When the file has a mistake in it, the page says that it
could not be read: nobody is trusted until you correct it, and the plugins
that were on are turned off at that start.

## Installing a plugin

A plugin comes as one file whose name ends in `.orplugin`, or as a
folder. A folder sent to you in a zip has to be extracted first; an
`.orplugin` file does not.

1. In **Settings > Plugins**, choose **Install from a file…** and pick the
   `.orplugin` file, or `openrecord-plugin.json` in the plugin's folder.
2. Open Record checks every file and shows what it found: the publisher,
   the version, the plugin's identifier, whose key signed it and each
   permission it asks for (such as **Switch the live scene**, **Show
   notifications** or **Provide a video source**). Nothing has been
   written yet.
3. Tick **I understand and want to allow this**, then **Allow and
   install**. **Cancel** or Escape installs nothing.

The plugin is installed turned off.

A package is refused, with the reason, when it is not signed, when it is
not signed with a key you trust, when its signature does not match, when
a file is missing, was added or was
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

A plugin whose files can no longer be read is listed by its identifier:
install it again from its file, or uninstall it. When some files of a
plugin could not be removed, because another program holds them, the page
says so.

A plugin that is on is stopped before its files change, and after an
update or a return to the version kept it is started again.

The plugins you turned on start again at the next launch, except in
[safe mode](recovery.md#when-open-record-itself-crashes). When a plugin
stops unexpectedly, a notice says so and Open Record starts it again in
a moment; after 4 stops in 10 minutes it is turned off, and you can turn
it on again on this page.

The plugins, their data, the marketplace's list and the publishers you trust
are all in one folder, `plugins`, in your settings folder. When that folder or its `plugins.json` cannot be read, the page
says so, no plugin runs, and Open Record leaves the files as they are.

## News from your registry

With a [registry named](#the-marketplace-tab), the Plugins page has a
panel **News from your registry**. It says which of your plugins have a
newer version and which the registry withdrew, from the list last read.

- **Check for updates** reads the list again. Opening the page does not:
  nothing connects before you press a button.
- **Update to…** downloads the new version and shows it there, with the
  same question as for a file.
- A withdrawn version is turned off when the list that withdraws it is
  read, and cannot be turned on again. Update the plugin, or uninstall it.

## The Marketplace tab

Browsing plugins needs a registry, an online list of them signed by who
runs it. Open Record has none of its own. A company, a community or you
can run one; it is named, with its address and key, in
`plugin-trust.json` ([the format](../plugin-sdk.md#signing-and-trust)).
Without one the tab says so.

With a registry named, the tab shows the plugins of the last list it
read:

- **Read the list**, then **Refresh the list**, connects to the registry.
  Nothing connects before you press it, at the start or when you open the
  tab.
- **Search plugins** looks in names, publishers, descriptions and
  identifiers. The categories, **All**, **Sources**, **Audio effects**,
  **Widgets**, **Destinations** and **Themes**, narrow the list.
- **Install…** and **Update to…** download the plugin, then open Settings
  > Plugins with the same question as for a file: what it is, who signed
  it and what it may do. Nothing is installed before you allow it.

A list that is not signed with the key you gave, is older than the last
one or has expired is refused, and the tab says why. A plugin the registry
withdraws is turned off at the next refresh. Above the list, the tab says
which plugins you have were withdrawn or have an update.

**Open Settings > Plugins** leads to the installed plugins: their
permissions, updates from a file, going back and uninstalling.

Not checked by hand for this guide: a real registry over the Internet,
and the tab on screen.
