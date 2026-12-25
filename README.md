# BlindRadio for Android

Screen-reader-first internet radio for Android phones, tablets and Android TV
(Android 10 to Android 17). The same engine as [BlindRadio for desktop](https://git.serrebiradio.com/serrebi/blindradio):
the same directories, gapless station changes with tuning hiss, song titles,
time-shift, recording, the equalizer and scheduled recordings.

[![Join SerrebiProjects on Telegram](https://img.shields.io/badge/Telegram-SerrebiProjects-2CA5E0?style=for-the-badge&logo=telegram&logoColor=white)](https://t.me/SerrebiProjects)

**Questions, bugs, or release news?** Join the [SerrebiProjects Telegram group](https://t.me/SerrebiProjects), the fastest place to get help.

More serrebi projects: [projects.serrebiradio.com](https://projects.serrebiradio.com)

YouTube and Twitch live streams play too: add a station by its link (Lists, Add
station by address) and BlindRadio plays the stream's audio only. A video link,
a channel's live page (youtube.com/@channel/live) and a Twitch channel
(twitch.tv/channel) all work.
If YouTube requires sign-in during detection or playback, open the stream in your browser.

## Tuning like a dial

Landing on a station plays it. With TalkBack, swipe right or left through the
list, or touch a station: each one you land on tunes in, and its song is spoken
when it settles. On Android TV, arrow up and down with the remote, or use the
channel keys. Without a screen reader, tap a station to play it.

Turn this off in Settings, General, "Play a station as I move to it": moving then
only selects, and a double tap (or OK, or a tap) plays.

Double tap the station playing to pause it, and again to resume. With the
time-shift buffer on (the default) pause holds the stream: resume picks up
where you left off.

## Actions instead of buttons

Each row carries its own actions. With TalkBack, open TalkBack's Actions menu on
it. Without TalkBack, long press it (or hold OK on a TV remote).

A station's actions:

- Add to Favorites, or Remove from Favorites
- Add to list: any of your lists or their folders, picked as a tree: a list first, then a
  folder inside it. Each level offers Put in this place first
- Station details: genre, country, format, what is playing, address
- Song history: what the station played lately
- Open homepage, Copy stream address
- Edit station (name, address, info), for stations in your lists
- Station sound: this station's own equalizer, audio channels, song title delay, song recognition,
  and Hide song titles from this station, for a station whose title changes too often to be useful
- Schedule recording or alarm
- Copy, Cut, Paste here, Move up, Move down, Delete (in your lists)

A folder's actions: Open, New folder, Paste into this folder, Copy folder, Cut
folder, Paste folder into this folder, Rename, Move up, Move down, Delete, Export
as playlist file, Export as folder of playlists. This list (in Menu) has Paste folder here too. In All Lists each list is a row with
Show this list on the main screen, Rename, Move up, Move down, Delete and Export.
A list or folder filed from a directory also has Update from directory: it reads the
directory folder again. New stations arrive in the same subfolders and a station whose
address changed follows it. Nothing is removed, and names you gave stations are kept.
This list (in Menu) has Update directory folders, for every such folder at once.

A Browse folder's actions: Open, and Add folder to list, which files the whole folder with
its subfolders in a list or folder you pick, linked to its directory for Update from directory.

The now-playing line at the top is a control too. Double tap it to pause or play.
When you tune in, titles sent by the station appear once audio starts.
Its TalkBack actions (or a long press) are the player: Stop, Back and Forward,
Go live, Previous and Next station, Volume up and down, Faster and Slower, Mute,
Record, Song history, and Say what is playing. Changing the volume while muted unmutes.

## The four buttons

- Lists: pick which list the main screen shows (Favorites, Recent, All Lists,
  SerrebiRadio, Custom Stations, your own lists). Also New list, Add station by
  address, Detect streams on a web page, including relative stream paths in player scripts.
  Both start with the address on the clipboard when it holds one whole web address.
  Detection follows a site's Listen Live links and pop-up players, and reads Triton
  (player.listenlive.co) and SecureNet players, used by many North American stations.
  Global Player, RadioPlay and Radio.co pages are read too. When a page shows no stream, stations in
  Moondust with that home page are listed.
  iHeartRadio station sites (kube933.iheart.com) and live pages (iheart.com/live/z100-1469/)
  give that station's own stream, as Browse lists it.
  You can also detect streams from YouTube, Twitch, and Football360 live links, and
  from MPEG-TS links on pages. Football360 playback requires access to the provider's feed.
  Enter an Icecast or SHOUTcast server address to list the streams it publishes.
  Play or file the results. Menu, Refresh results checks the same page again and
  keeps your selected stream when it is still available.
  Menu also offers Import playlist file, Import folder of
  playlists, and Get the SerrebiRadio list. The SerrebiRadio list also follows
  itself: at start and every six hours BlindRadio asks whether it changed, downloads
  it only when it has, and adds its new stations. Nothing is removed, and a deleted
  SerrebiRadio list stays deleted.
- Search: every directory at once, by station name. The best match comes first:
  exactly the name you typed, then names that begin with it, then names that contain it, popular
  ones first. More results are added below your row while you listen. Opening Search downloads the
  big station lists, up to about 20 MB the first time. Menu, Search filters adds
  genre, country, language and sort. Menu, Recent searches has your last 10 names.
- Browse: Radio Browser, TuneIn, iHeartRadio, SHOUTcast, Icecast, Live365 and the
  rest, folder by folder. Locus Sonus Soundmap carries live environmental audio.
  Credit [Locus Sonus Vitae](https://locusonus.org/) if you reuse its sounds.
  Menu, Sort changes a directory's order. Networks is sorted
  by language: Chinese (RTHK), English, Estonian (ERR), French (Radio France, Radio-Canada), Japanese
  (J1 Radio), Polish (with Polska from rstreams.ovh, the licensed Polish
  stations on air), Romanian (Radio România), Russian (Radio Record), Spanish (RNE) and Swedish (Sveriges Radio). Radio Receivers is described below. Polska keeps its copy and downloads
  again only when the file has changed; offline, the kept copy still works.
- Menu: everything else, below.

On a saved station, open its row actions and choose Find replacement stream. Tap a result
to preview it. Open the result's row actions and choose Use this stream to confirm the new
address for the saved station and its future scheduled recordings.

Back goes up one level. Playback keeps going with the screen off or in another
app; the notification, a headset button or the TV remote's media keys control it.

## Radio receivers

Browse, Radio Receivers lists radios that people have connected to the web. FM Radio
(FM-DX) has FM tuners by country; some also receive long wave, medium wave and shortwave.
Shortwave (KiwiSDR) covers long wave, medium wave and shortwave. Many Bands (OpenWebRX) covers
whatever its owner set up. Play one like any station, or add one by the address of its page.

While one plays, Menu, Tune receiver (also an action of the now-playing line) has Tune up,
Tune down, the step, a box for a frequency, and the mode. The box is in kHz on shortwave and in
MHz on FM and above. Add frequency to Favorites saves a KiwiSDR or OpenWebRX receiver where it is tuned.

- Filter width (KiwiSDR and OpenWebRX): how much of the band you hear. Narrow it to cut out a
  station next to yours. Automatic is the mode's own width, and a new mode goes back to it.
- Squelch (OpenWebRX): silence while the signal is weaker than the level you pick. A level
  nearer zero needs a stronger signal.
- Text decoder (OpenWebRX): turns Morse code, RTTY and PSK into text, at the end of the window.
  The list has the decoders this receiver offers. Tone to decode is the pitch of the signal you
  want, 1000 Hz at first. A weak signal gives wrong letters.
- Force mono for everyone listening (FM-DX, where the receiver has it): less hiss on a weak
  station. It changes the sound for all its listeners.

Which mode to use: AM for broadcast stations on long wave, medium wave and shortwave, and for
aircraft. Synchronous AM (KiwiSDR) is steadier when the signal fades. USB for amateur radio on
14 MHz and up, and for ships. LSB for amateur radio below 10 MHz. CW for Morse code. Narrowband FM
for two-way radio, mostly above 30 MHz. Wide FM for FM broadcast stations. If a voice sounds like a
duck, change between USB and LSB.

An FM-DX receiver is one radio shared by everyone listening to it, so tuning it changes what
they all hear. Tune receiver says how many others are listening, and where the receiver went
when somebody else tunes it. BlindRadio never tunes one unless you ask. On KiwiSDR you tune only for
yourself. Receivers have few places, and some owners limit how long you can listen.

## Folders of playlists

Import a playlist file to read M3U, M3U8, PLS, XSPF or ASX. Import folder of playlists picks a folder on the device: as a new list named after
it, or into Custom Stations. Each playlist file in it (M3U, M3U8, PLS) becomes a
folder named after the file, and each subfolder stays a subfolder. A station already
in the list lands only once. Export as folder of playlists makes a new folder,
named after the list, inside the folder you pick: one playlist file for each top
folder, with its subfolders kept inside the file. Importing it back brings the same
folders. Export as playlist file keeps folders too.

## Menu

- Player: the same commands as the now-playing line.
- Time-shift: Pause or resume, Back and Forward by the seek step, Start of buffer,
  Go live, Previous and Next song in the buffer, Faster, Slower and Normal speed.
  Speed runs from 0.5x to 2x in steps of 0.01, such as 1.01x or 0.99x. Faster
  catches up on a program you went back in, then plays live at normal speed;
  slower falls behind live.
- Recording: Record or Stop recording, Pause recording, Record songs as separate
  files, Save the whole buffer, Save this song, Save the previous song, Save every
  song in the buffer, and Where are my recordings. Recordings go to Music/BlindRadio
  (on Android 10, the app's own Music folder), where file and music apps find them.
- Sound: Volume (a slider TalkBack moves with swipes up and down), Mute, the
  Equalizer (presets, ten bands, and presets of your own to save, apply and delete), Audio channels (stereo, mono, left, right),
  and the Sleep timer.
- **Flat playlist view** and **Grouped playlist view** are in **This list** at
  a playlist's top level. Each playlist remembers its view. Flat view uses the
  original file order, then lists other stations in library order. To recover
  the file order for an older playlist, use **Get the SerrebiRadio list** or
  reimport the original file into the same list. Existing stations keep their
  folders. Switch to grouped view to move stations within their folders.

- This list: Filter this list, Go to the playing station, Play random station, New folder, Paste here,
  New list, Import playlist file, Import folder of playlists, Export as playlist
  file, Export as folder of playlists.
- Scheduled recordings: each one a row; its actions turn it on or off or delete it.
  Schedule new ones from a station's actions. A schedule starts BlindRadio by itself
  at its time, records in the background without interrupting what you hear, and
  stops when its time is up. An alarm plays the station instead.
- Settings, Check for updates, Help, What's new, Report an issue on GitHub, About.
- Report an issue on GitHub asks for a title and a description. Open GitHub shows
  GitHub's new issue page with both filled in and your BlindRadio version and device
  added. Sign in on GitHub and press Create.

## Settings

General: Play a station as I move to it; Announce song titles; Announce
connection status; Announce actions; Close Browse and Search when a station
plays; Play the last station at startup; Show every station of a list in one
list (off: lists open as their folders, to walk into); Check for updates every
day; Report plays to Radio Browser; Play a sound when a search is done.

Sync favorites through a shared folder keeps Favorites the same on your Android devices and
computers. Pick a folder that another app, such as Syncthing, already copies between them, and pick
it on each device. BlindRadio syncs while its main screen is open: when it opens, shortly after you
change your stations, and every minute. A favorite you add, edit or remove on one device goes
the same way on the others, and the newest change wins. The order of favorites, empty folders, other
lists and settings are not synced. Removing all favorites at once does not last: BlindRadio takes an empty
Favorites for lost data and brings them back. The files are plain text, so anyone who can open the folder can
read your station names and addresses, along with any password inside an address.

Playback: FM sound between stations; Audio channels; Start buffer; Refill limit
after dropouts; HLS segments behind live; Time-shift buffer on or off, its
minutes (5 by default on Android: each minute holds about 11 MB of memory),
the seek step, and Speed keeps the pitch (off is tape speed, pitch follows speed). Or keep the buffer as the station sends it: hours of audio in a
size you set (200 MB by default).

Recording: format (as the station sends it, MP3, WAV, FLAC), MP3 bitrate and
variable bitrate, Record songs as separate files, and the recordings folder.

Songs: song recognition with AudD for stations that send no titles (paste an
AudD token from audd.io), and scrobbling of songs that play a minute or more.
ListenBrainz: paste your user token. ListenBrainz server stays blank for
listenbrainz.org; for your own server, or Maloja or Koito, type its address up
to the part before /1/. Check ListenBrainz says whose token it is, or why it was
refused. Libre.fm: type your user name and password, then Sign in to Libre.fm.
Only the sign-in is kept, never the password. Clear the user name to sign out.

Directories: turn any directory off; it leaves Browse and Search.

## Keys

On a TV remote or a keyboard: Play/Pause, Stop, Rewind and Fast forward (seek),
Previous and Next (station), Record, Channel up and down (the dial), Menu. A letter
key in a list jumps to the next row starting with it.

## Install

Download `BlindRadio-Android-vX.Y.Z.apk` from the
[releases](https://git.serrebiradio.com/serrebi/BlindRadio-Android/releases) and open it.
One APK runs on 32-bit and 64-bit ARM: phones, tablets and TVs. Check for updates
in Menu downloads and installs new releases (allow BlindRadio to install apps
the first time).

## Building

Needs the Android SDK with NDK 27.3.13750724, JDK 21, Rust with
`rustup target add armv7-linux-androideabi aarch64-linux-android`,
and `cargo install cargo-ndk`. Then `./gradlew assembleRelease`: Gradle runs cargo-ndk
for the engine first.

## License

MIT.

## Credits

See [CREDITS.md](CREDITS.md) for where the ideas behind this project came from, and the third-party projects it builds on.
