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
- Song history: what the station played lately, or for a station that publishes no list, what you heard
  since you tuned in. Pick a song to copy it
- Open homepage, Copy stream address
- Edit station (name, address, info), for stations in your lists. Get the name from the station fills in
  the name. Scheduled recordings of the station follow the change
- Station sound: this station's own equalizer (your saved presets too), audio channels, song recognition,
  scrobbling, time-shift minutes, song title delay,
  and Hide song titles from this station, for a station whose title changes too often to be useful
- Schedule recording or alarm
- Export as playlist file, Play random station from the same list
- Copy, Cut, Paste here, Move up, Move down, Delete (in your lists)

A folder's actions: Open, New folder, Paste into this folder, Copy folder, Cut
folder, Paste folder into this folder, Rename, Move up, Move down, Delete, Export
as playlist file, Export as folder of playlists, and Add all stations to a list, which copies every station
under it, without the folders, into a list or folder you pick. This list (in Menu) has Paste folder here too. In All Lists each list is a row with
Show this list on the main screen, Rename, Move up, Move down, Delete and Export.
A list or folder filed from a directory also has Update from directory: it reads the
directory folder again. New stations arrive in the same subfolders and a station whose
address changed follows it. Nothing is removed, and names you gave stations are kept.
This list (in Menu) has Update directory folders, for every such folder at once.

A Browse folder's actions: Open, and Add folder to list, which files the whole folder with
its subfolders in a list or folder you pick, linked to its directory for Update from directory.
Export as playlist file saves what is in it, up to 5,000 stations. Move up and Move down put the folders of a
level in the order you like, and BlindRadio keeps it.

The now-playing line at the top is a control too. Double tap it to pause or play.
When you tune in, titles sent by the station appear once audio starts.
Its TalkBack actions (or a long press) are the player: Stop, Back and Forward,
Go live, Previous and Next station, Volume up and down, Faster and Slower, Mute,
Record, Playing station details, Song history, and Say what is playing. Playing station details has
the address and the rest, also for a station that is not on the screen. Changing the volume while muted unmutes.

## The four buttons

- Lists: pick which list the main screen shows (Favorites, Recent, All Lists,
  SerrebiRadio, Custom Stations, your own lists). Also New list, Add station by
  address, Play an address without saving, Detect streams on a web page, including relative stream paths in player scripts.
  Add station by address files the station where you choose, and can get its name from the station.
  They start with the address on the clipboard when it holds one whole web address.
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
  Menu, Sort changes a directory's order, with Reverse order to turn it around. Networks is sorted
  by language: Chinese (RTHK), Czech (Český rozhlas), Danish (DR), Dutch (NPO, VRT, Qmusic and more), English,
  Estonian (ERR), Finnish (Yle), French (Radio France, Radio-Canada, RTS), German (the ARD broadcasters,
  Deutschlandfunk, ORF, SRF and more), Italian (RAI, Radio 105, RTL 102.5 and more), Japanese
  (J1 Radio), Norwegian (NRK), Polish (with Polska from rstreams.ovh, the licensed Polish
  stations on air), Portuguese (RTP), Romanian (Radio România), Russian (Radio Record), Spanish (RNE) and
  Swedish (Sveriges Radio). Radio Receivers is described below. Polska keeps its copy and downloads
  again only when the file has changed; offline, the kept copy still works.
  Under German, choose Sportschau live for the 1. or 2. Fußballbundesliga. Konferenz covers
  matches together. Spiel 1 through Spiel 9 carry individual matches.
- Menu: everything else, below.

On a saved station, open its row actions and choose Find replacement stream. Tap a result
to preview it. Open the result's row actions and choose Use this stream to confirm the new
address for the saved station and its future scheduled recordings.

Back goes up one level. Playback keeps going with the screen off or in another
app; the notification, a headset button or the TV remote's media keys control it.

## Radio receivers

Browse, Radio Receivers lists radios that people have connected to the web, in folders by what you
want to hear, each sorted by country:

- FM Radio: every FM receiver. FM Radio You Can Tune: only those whose owner lets you change the frequency.
- AM and Shortwave: long wave, medium wave and shortwave.
- Digital Radio (DAB).
- Aircraft, Marine and Two-Way: VHF and UHF.

Play one like any station, or add one by the address of its page. A SpyServer has an address that
starts with sdr://.

While one plays, Menu, Tune receiver (also an action of the now-playing line) has these controls.
Each shows only where the receiver has it.

- Band: the bands the owner set up, such as FM or shortwave. Another band moves the radio for
  everyone on it.
- Program: the stations inside a digital radio channel.
- Seek up and Seek down (all but digital radio): go to the next station, stop on it and say its
  frequency. Press again to stop sooner. On FM a station counts when the receiver hears it in stereo or
  reads its RDS. Otherwise, and always on AM, shortwave and narrow FM, it counts when it is much stronger
  than the band around it, so a seek can stop on noise or pass a weak station.
- Tune up, Tune down, the step, and a box for a frequency. The box is in kHz on shortwave and in MHz
  on FM and above. Tune to this frequency goes there. When you typed nothing new, it finds the best spot.
- Find the best spot: tries a little to each side of the station you hear, up to 5 kHz on AM and
  shortwave and 100 kHz on FM, and stays where it is strongest. It takes 6 to 20 seconds. Press it again
  to stop and go back. On AM the sound is muffled meanwhile. In LSB, USB and CW it is only a help,
  because it goes by how loud the voices or signals are.
- Mode: see below.
- Frequency directory: what is on shortwave, medium wave and long wave, from the EiBi schedules. Type a
  station, a language, a country or a frequency, or leave it blank for everything. Pick a
  result to tune there in the right mode. Only what is on now is on at first.
- Receiver chat (where the owner has one): see below.
- Add frequency to Favorites, and Add frequency to a list: save the receiver where it is tuned. A saved FM-DX
  receiver goes to its frequency when nobody else is listening. With others on it, it stays where they have it.
- Copy stream address: an address that opens the receiver on this frequency. You can paste it into Play an
  address without saving, Add station by address or Edit station.

More controls opens the rest:

- Filter width: how much of the band you hear. Narrow it to cut out a station next to yours.
  Automatic is the mode's own width, and a new mode goes back to it.
- Low and high cut: the two sides of the filter, in Hz from the frequency, so you can move one and keep the other.
- Antenna and Tuner filters (FM-DX): these change the sound for everyone listening.
- Squelch (OpenWebRX): silence while the signal is weaker than the level you pick. A level
  nearer zero needs a stronger signal.
- Text decoder (OpenWebRX): turns Morse code, RTTY and PSK into text, at the end of the window.
  The list has the decoders this receiver offers. Tone to decode is the pitch of the signal you
  want, 1000 Hz at first. A weak signal gives wrong letters.
- Force mono for everyone listening (FM-DX): less hiss on a weak station.

The end of the window says the frequency, band, station, station code, how far away the transmitter
is, stereo or mono, signal, other listeners and range, as far as the receiver knows them.

Which mode to use: AM for broadcast stations on long wave, medium wave and shortwave, and for
aircraft. Synchronous AM is steadier when the signal fades. USB for amateur radio on
14 MHz and up, and for ships. LSB for amateur radio below 10 MHz. CW for Morse code. Narrowband FM
for two-way radio, mostly above 30 MHz. Wide FM for FM broadcast stations. If a voice sounds like a
duck, change between USB and LSB.

An FM-DX receiver or a SpyServer is one radio shared by everyone listening to it, so tuning it changes what
they all hear. Tune receiver says how many others are listening, where the receiver tells, and where it went
when somebody else tunes it. BlindRadio never tunes one unless you ask. On KiwiSDR and UberSDR you tune only for
yourself. Receivers have few places, and some owners limit how long you can listen.

### Receiver chat

Some FM-DX, OpenWebRX and UberSDR receivers have a chat. Tune receiver, Receiver chat opens it. The
button is there only where the owner has turned the chat on. KiwiSDR and SpyServer have none.

Type your name once, then a message, and press Send. You hear Message sent once the receiver has it. If it
refuses the message, you hear why, and the text is back in the box. UberSDR takes a name of up to 15 letters and
digits, so yours can be shortened there. The messages are below, newest first.

Ask to tune: type a frequency, and BlindRadio writes a polite request into the message box. Change it as
you like, then press Send. UberSDR does not have this button, because everyone tunes alone there. On a receiver that
does not let you tune, Tune receiver opens the chat at once, so you can ask someone who may tune it.

Everyone on the receiver can read your messages and your name, and the owner may keep them. BlindRadio sends
nothing by itself.

New messages are spoken while the receiver plays and the app is on screen. Announce receiver chat messages in
Settings turns that off. Your name on radio receivers is there too. KiwiSDR receivers show that name in
their list of listeners, from the next time you play one.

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
  files, Save the whole buffer, Save this song, Save the previous song, Save the next song, Save every
  song in the buffer, and Where are my recordings. Recordings go to Music/BlindRadio
  (on Android 10, the app's own Music folder), where file and music apps find them.
  A recording goes on in the background when you play another station: the now-playing line says which
  station is recording, and Stop recording ends it. Stop ends the recording only when the station you hear
  is the one recording.
- Sound: Volume (a slider TalkBack moves with swipes up and down), Mute, the
  Equalizer (presets, ten bands, and presets of your own to save, apply and delete), Audio channels (stereo, mono, left, right),
  and the Sleep timer. Settings, Playback has what happens when it ends.
- **Flat playlist view** and **Grouped playlist view** are in **This list** at
  a playlist's top level. Each playlist remembers its view. Flat view uses the
  original file order, then lists other stations in library order. To recover
  the file order for an older playlist, use **Get the SerrebiRadio list** or
  reimport the original file into the same list. Existing stations keep their
  folders. Switch to grouped view to move stations within their folders.

- This list: Filter this list, Go to the playing station, Play random station, New folder, Paste here,
  New list, Import playlist file, Import folder of playlists, Export as playlist
  file, Export as folder of playlists. Filter this list also looks in the folders of a list. Go to the
  playing station opens the folder it is in.
- Scheduled recordings: each one a row; its actions turn it on or off, edit it or delete it.
  The row says the next start. Deleting one while it records ends the recording.
  Schedule new ones from a station's actions. A schedule starts BlindRadio by itself
  at its time, records in the background without interrupting what you hear, and
  stops when its time is up. An alarm plays the station instead.
- Settings, Check for updates, Help, What's new, Report an issue on GitHub, About.
- Report an issue on GitHub asks for a title and a description. Open GitHub shows
  GitHub's new issue page with both filled in and your BlindRadio version and device
  added. Sign in on GitHub and press Create.

## Settings

BlindRadio is in English and Polish, and follows the language of the device. On Android 13 and later
you can pick another one for it in the system settings, Apps, BlindRadio, Language.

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
the seek step (5 to 60 seconds), and Speed keeps the pitch (off is tape speed, pitch follows speed). Or keep the buffer as the station sends it: hours of audio in a
size you set (200 MB by default). When the sleep timer ends is Stop playing, or Stop and close
BlindRadio: you hear a warning 15 seconds before it closes, and Sleep timer, Off cancels. BlindRadio
does not close while something records.

Recording: format (as the station sends it, MP3, WAV, FLAC), MP3 bitrate and
variable bitrate, Record songs as separate files, and the recordings folder.

Songs: song recognition with AudD for stations that send no titles (paste an
AudD token from audd.io), and scrobbling of songs that play a minute or more.
ListenBrainz: paste your user token. ListenBrainz server stays blank for
listenbrainz.org; for your own server, or Maloja or Koito, type its address up
to the part before /1/. Check ListenBrainz says whose token it is, or why it was
refused. Libre.fm: type your user name and password, then Sign in to Libre.fm.
Only the sign-in is kept, never the password. Clear the user name to sign out.

Directories and Networks: turn any of them off, and it leaves Browse and Search. Turn all on and Turn
all off change a whole group at once.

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
