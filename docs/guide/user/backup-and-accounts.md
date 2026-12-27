# Settings backup and accounts

Part of the [Open Record user guide](../user-guide.md).

## Settings backup

Settings > Advanced has a **Settings backup** section. Export saves your
settings in one file that you can import there or on another computer.
Import and reset take effect the next time Open Record starts, and each
file they replace is kept beside it as a copy.

- **Export settings…** writes one file (named
  `open-record-settings.json` by default) holding your preferences, the
  Production layout, your scenes and scene collections with studio mode,
  the audio routing with the buffer sizes, and your destinations with
  the upload speed and the relay.
- **Import settings…** reads such a file and says what it would do:
  which of your settings it replaces (kept as copies), which it adds and
  which it leaves as they are. After you confirm, the import waits for
  the next start. **An import can delete saved keys**: see below.
- **Reset to defaults…** asks first, then resets every setting the next
  time Open Record starts. Each settings file is kept beside it as a
  copy, and the stream keys of your destinations are deleted from the
  credential store.
- While an import or a reset waits, the section says so and offers
  **Cancel the import** or **Cancel the reset**.

**What an export leaves out.** Stream keys, platform sign-ins and SRT
passphrases stay in the system's credential store and are never written
to the file. Imported on the same computer, the destinations that did not
change since find their keys again; on another computer, add each key
again. Plugins, crash logs and `oauth-providers.json` are not part of an
export either.

**What an export does hold.** The addresses you typed for browser sources,
network streams and network sounds, whole, and a server address with
anything you pasted into it. The address of an alert or goal overlay often
holds a private token: whoever has it can open the overlay. The file also
names your channels, window titles and the folders of your files. Give an
export only to someone who may have all of that, or make a new address on
the overlay's site afterwards.

**An import can delete saved keys.** When one of your destinations is
missing from the file, or has another name, platform, protocol or server
there, its stream key and its sign-in are deleted from this computer when
the import is applied, so that a file cannot send your key to another
server. The relay's key is deleted too when the file names another relay.
The copies kept of your settings hold no key and do not bring one back:
write it down first, or get it from the platform again. The page says how many
destinations lose their key before you confirm; it does not name the relay.

Not checked by hand for this guide: an import or a reset applied at a
real start.

## Platform accounts

Settings > Accounts connects your channels.

**Add a channel by signing in.** On Twitch, YouTube and Kick, press
**Connect** on the platform and finish in your browser. Your channel appears
among the destinations with its server and stream key: nothing to copy. If
it was there already, its key is brought up to date. On YouTube, Open Record
makes a stream of its own, and opens the broadcast when you go live.

**TikTok and Instagram** give no key to other apps. **Get the key** opens
their page, **Use a stream key** the form to paste it in. TikTok shows a key
only to accounts it allows to use streaming software.

If a platform says "Sign-in is not set up for this platform", this version
was built without it: use a stream key.

**A destination you added yourself** can take an account too:

1. **Connect** opens the platform's sign-in page in your browser. The
   page waits ("Waiting for the browser: finish the sign-in there.");
   **Cancel** stops waiting.
2. The browser comes back to Open Record on this computer only, and the
   sign-in is kept in the system's credential store. The destination
   then reads **Account connected**.
3. **Refresh** checks that the platform still accepts the sign-in;
   **Disconnect** removes it here and asks the platform to revoke Open
   Record's access. When only the copy on this computer could be
   removed, the page says so and asks you to remove the access on the
   platform's own page too.

**What a connected account does.** With it you
can write in a Twitch, YouTube or Kick chat and read a YouTube one
([Streaming](streaming.md#the-chat)), and Go Live sets the title and
category saved for a Twitch, YouTube, Kick or X destination. Go Live still
streams with the destination's stream key. Not tried with a real platform
account for this guide.

**Where it goes.** Open Record talks to Twitch and YouTube directly. Kick
wants a password of the app's own, which cannot be in the app: its sign-in
passes through openrecord.studio, which adds it and keeps nothing. Your
sign-ins stay in this computer's credential store.
